// @vitest-environment node
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { describe, expect, it } from 'vitest'
import { ContractVersion, EnvelopeSchema } from '../gen/mmk_pb'

const golden = readFileSync(join(import.meta.dirname, '../../../proto/testdata/envelope.bin'))

describe('core contract', () => {
  it('is contract version 1', () => {
    expect(ContractVersion.CURRENT).toBe(1)
  })

  it('decodes the golden envelope', () => {
    const env = fromBinary(EnvelopeSchema, golden)
    expect(env.body.case).toBe('event')
    if (env.body.case !== 'event') return
    const body = env.body.value.body
    expect(body.case).toBe('facts')
    if (body.case !== 'facts') return
    expect(body.value.sentUnixNs).toBe(1700000000123456789n)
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
              sentUnixNs: 1700000000123456789n,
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
