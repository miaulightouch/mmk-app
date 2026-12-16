import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { EnvelopeSchema, Region } from '../../proto/gen/mmk_pb'
import { FrameQueue, onEachFrame } from '../frames'

describe('FrameQueue', () => {
  it('drains in order, then is empty', () => {
    const q = new FrameQueue<number>()
    q.push(1)
    q.push(2)
    q.push(3)
    expect(q.drain()).toEqual([1, 2, 3])
    expect(q.drain()).toEqual([])
  })
})

describe('onEachFrame', () => {
  afterEach(() => vi.unstubAllGlobals())

  function fakeFrames() {
    const callbacks = new Map<number, FrameRequestCallback>()
    let next = 1
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      callbacks.set(next, cb)
      return next++
    })
    vi.stubGlobal('cancelAnimationFrame', (id: number) => callbacks.delete(id))
    return {
      frame() {
        const pending = [...callbacks.entries()]
        callbacks.clear()
        for (const [, cb] of pending) cb(0)
      },
    }
  }

  it('applies what was pushed between two frames at the next frame, once', () => {
    const frames = fakeFrames()
    const q = new FrameQueue<number>()
    const applied: number[][] = []
    onEachFrame(q, (items) => applied.push(items))
    q.push(1)
    q.push(2)
    expect(applied).toEqual([])
    frames.frame()
    expect(applied).toEqual([[1, 2]])
    frames.frame()
    expect(applied).toEqual([[1, 2]])
    q.push(3)
    frames.frame()
    expect(applied).toEqual([[1, 2], [3]])
  })

  it('keeps running after apply throws', () => {
    const frames = fakeFrames()
    const q = new FrameQueue<number>()
    const applied: number[][] = []
    onEachFrame(q, (items) => {
      applied.push(items)
      if (items[0] === 1) throw new Error('boom')
    })
    q.push(1)
    expect(() => frames.frame()).toThrow(/boom/)
    q.push(2)
    frames.frame()
    expect(applied).toEqual([[1], [2]])
  })

  it('stops after cancel', () => {
    const frames = fakeFrames()
    const q = new FrameQueue<number>()
    const apply = vi.fn<(items: number[]) => void>()
    const cancel = onEachFrame(q, apply)
    cancel()
    q.push(1)
    frames.frame()
    expect(apply).not.toHaveBeenCalled()
  })
})

describe('combat fact envelopes', () => {
  it('round-trips a hit revision with absent attacker and account', () => {
    const env = create(EnvelopeSchema, {
      body: {
        case: 'event',
        value: {
          body: {
            case: 'facts',
            value: {
              facts: [
                {
                  tsNs: 31n,
                  region: Region.TW,
                  sourceGeneration: 3n,
                  body: {
                    case: 'hit',
                    value: {
                      hitId: 23n,
                      revision: 2,
                      targetInstanceId: (1n << 64n) - 1n,
                      damage: 0n,
                      countable: true,
                    },
                  },
                },
              ],
            },
          },
        },
      },
    })

    const decoded = fromBinary(EnvelopeSchema, toBinary(EnvelopeSchema, env))
    expect(decoded).toEqual(env)
    if (decoded.body.case !== 'event') throw new Error('expected event')
    const event = decoded.body.value
    if (event.body.case !== 'facts') throw new Error('expected facts')
    const fact = event.body.value.facts[0]!
    expect(fact.accountId).toBeUndefined()
    if (fact.body.case !== 'hit') throw new Error('expected hit')
    expect(fact.body.value.attackerInstanceId).toBeUndefined()
  })

  it('decodes a legacy CaptureEnded with source generation zero', () => {
    const decoded = fromBinary(EnvelopeSchema, Uint8Array.of(0x1a, 2, 0x2a, 0))
    expect(decoded.body).toMatchObject({
      case: 'event',
      value: { body: { case: 'captureEnded', value: { sourceGeneration: 0n } } },
    })
  })
})
