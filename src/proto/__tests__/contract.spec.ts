// @vitest-environment node
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { describe, expect, it } from 'vitest'
import { ContractVersion, EntityAction, EntityKind, EnvelopeSchema, FactBatchSchema, Region } from '../gen/mmk_pb'

const golden = readFileSync(join(import.meta.dirname, '../../../proto/testdata/envelope.bin'))

describe('core contract', () => {
  it('is contract version 1', () => {
    expect(ContractVersion.CURRENT).toBe(1)
  })

  it('character_facts_round_trip', () => {
    const instanceId = 18_446_744_073_709_551_615n
    const source = { tsNs: 31n, region: Region.TW, sourceGeneration: 3n }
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
