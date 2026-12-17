// @vitest-environment node
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { create, fromBinary, type MessageInitShape, toBinary } from '@bufbuild/protobuf'
import { describe, expect, it } from 'vitest'
import {
  CaptureEndedSchema, ContentStatus, ContractVersion, EntityAction, EntityKind, EnvelopeSchema, FactBatchSchema, FactSchema,
  NameKind, PageKind, ParameterKind, ParameterOrigin, PartyRosterSchema, Region, RequestSchema, ResponseSchema,
} from '../gen/mmk_pb'

const golden = readFileSync(join(import.meta.dirname, '../../../proto/testdata/envelope.bin'))

describe('core contract', () => {
  it('content_round_trip', () => {
    const scope = { region: Region.JP, sourceGeneration: 9007199254740993n }
    const key = { kind: NameKind.SKILL, key: '42' }
    const queries = [
      { case: 'names' as const, value: { keys: [key] } },
      { case: 'page' as const, value: { kind: PageKind.DAILY_MISSION, limit: 1, cursor: 'a' } },
      { case: 'parameter' as const, value: { kind: ParameterKind.SKILL_COEFFICIENT, subject: key, level: 0 } },
      { case: 'icon' as const, value: key },
    ]
    for (const body of queries) {
      const req = create(RequestSchema, { body: { case: 'content', value: { ...scope, body } } })
      const bytes = toBinary(RequestSchema, req)
      expect(bytes[0]).toBe(0x3a)
      expect(fromBinary(RequestSchema, bytes)).toEqual(req)
    }
    const replies = [
      { case: 'names' as const, value: { items: [{ status: ContentStatus.UNTRANSLATED, text: '', originalLanguage: 'ja' }] } },
      { case: 'page' as const, value: { nextCursor: 'b' } },
      { case: 'parameter' as const, value: { origin: ParameterOrigin.TABLE, value: 0, source: 'ref' } },
      { case: 'png' as const, value: Uint8Array.of(0, 255) },
    ]
    for (const body of replies) {
      const value = { ...scope, status: ContentStatus.OK, revision: 2n, body }
      const res = create(ResponseSchema, { body: { case: 'content', value } })
      const bytes = toBinary(ResponseSchema, res)
      expect(bytes[0]).toBe(0x32)
      const decoded = fromBinary(ResponseSchema, bytes).body
      expect(decoded).toEqual(res.body)
      if (decoded.case !== 'content') throw new Error('missing content')
      const reply = decoded.value
      expect(reply.sourceGeneration).toBe(9007199254740993n)
      expect(reply.body.value).toMatchObject(body.value)
    }
  })

  it('is contract version 1', () => {
    expect(ContractVersion.CURRENT).toBe(1)
  })

  it.each([
    { eof: undefined, bytes: [8, 7] },
    { eof: 0n, bytes: [8, 7, 16, 0] },
    { eof: 42n, bytes: [8, 7, 16, 42] },
    { eof: -1n, bytes: [8, 7, 16, 255, 255, 255, 255, 255, 255, 255, 255, 255, 1] },
  ])('preserves CaptureEnded generation and recording EOF $eof', ({ eof, bytes }) => {
    const wire = Uint8Array.from(bytes)
    const end = fromBinary(CaptureEndedSchema, wire)
    expect(end.sourceGeneration).toBe(7n)
    expect(end.recordingEofNs).toBe(eof)
    expect(toBinary(CaptureEndedSchema, end)).toEqual(wire)
  })

  it('keeps teammate status unknown on legacy positions', () => {
    const bytes = Uint8Array.of(0x6a, 9, 8, 42, 16, 0, 29, 0, 0, 160, 63)
    const fact = fromBinary(FactSchema, bytes)
    expect(fact.body).toMatchObject({
      case: 'characterPosition',
      value: { instanceId: 42n, zoneGeneration: 0n, x: 1.25, y: 0 },
    })
    expect(fact.body.value).not.toHaveProperty('isTeammate')
    expect(toBinary(FactSchema, fact)).toEqual(bytes)
  })

  it('character_facts_round_trip', () => {
    const instanceId = 18_446_744_073_709_551_615n
    const source = { tsNs: 31n, region: Region.TW, sourceGeneration: 3n }
    const zoneGeneration = 18_446_744_073_709_551_615n
    const roster = (change: MessageInitShape<typeof PartyRosterSchema>['change']) => ({
      ...source,
      body: { case: 'partyRoster' as const, value: { zoneGeneration, localCharacterId: 'self', change } },
    })
    const original = create(FactBatchSchema, {
      facts: [
        {
          ...source,
          body: { case: 'entity', value: { instanceId, action: EntityAction.UPSERT, kind: EntityKind.PLAYER } },
        },
        { ...source, body: { case: 'characterPosition', value: { instanceId, x: 0, y: -2.5 } } },
        {
          ...source,
          body: { case: 'hit', value: { hitId: 7n, revision: 1, targetInstanceId: instanceId, damage: 0n } },
        },
        {
          ...source,
          body: { case: 'characterPosition', value: { instanceId: 42n, zoneGeneration: 0n, x: 1.25, y: 0 } },
        },
        roster({ case: 'snapshot', value: { characterIds: ['self', 'peer'] } }),
        {
          ...source,
          body: { case: 'characterPosition', value: { instanceId, zoneGeneration, x: -1, y: 2, isTeammate: true } },
        },
        roster({ case: 'added', value: 'third' }),
        roster({ case: 'removed', value: 'peer' }),
        roster({ case: 'snapshot', value: { characterIds: [] } }),
        roster({ case: 'invalidated', value: {} }),
      ],
    })
    const decoded = fromBinary(FactBatchSchema, toBinary(FactBatchSchema, original))
    expect(decoded).toEqual(original)
    expect(decoded.facts[1]!.body).toMatchObject({
      case: 'characterPosition',
      value: { instanceId, x: 0, y: -2.5 },
    })
    expect(decoded.facts[1]!.body.value).not.toHaveProperty('zoneGeneration')
    expect(decoded.facts[3]!.body.value).toMatchObject({ zoneGeneration: 0n })
    expect(decoded.facts[5]!.body.value).toMatchObject({ isTeammate: true })
    expect(decoded.facts[8]!.body).toMatchObject({
      case: 'partyRoster',
      value: { change: { case: 'snapshot', value: { characterIds: [] } } },
    })
    expect(decoded.facts[9]!.body.value).toMatchObject({ change: { case: 'invalidated' } })
  })

  it('decodes the golden envelope', () => {
    const env = fromBinary(EnvelopeSchema, golden)
    expect(env.body.case).toBe('event')
    if (env.body.case !== 'event') return
    const body = env.body.value.body
    expect(body.case).toBe('facts')
    if (body.case !== 'facts') return
    const fact = body.value.facts[0]!
    expect(fact.tsNs).toBe(-5n)
    expect(fact.body.case).toBe('synthetic')
    if (fact.body.case !== 'synthetic') return
    expect(fact.body.value.seq).toBe(42n)
    expect([...fact.body.value.pad]).toEqual([0xab, 0xab, 0xab])
  })

  it('encodes the same object to the golden bytes', () => {
    const env = create(EnvelopeSchema, {
      body: {
        case: 'event',
        value: {
          body: {
            case: 'facts',
            value: {
              facts: [
                {
                  tsNs: -5n,
                  body: { case: 'synthetic', value: { seq: 42n, pad: new Uint8Array([0xab, 0xab, 0xab]) } },
                },
              ],
            },
          },
        },
      },
    })
    expect(Buffer.from(toBinary(EnvelopeSchema, env)).equals(golden)).toBe(true)
  })
})
