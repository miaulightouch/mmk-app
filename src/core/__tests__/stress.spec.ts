import { describe, expect, it } from 'vitest'
import {
  runLevel,
  type Counters,
  type FactObservation,
  type Level,
  type StressDeps,
} from '../stress'

const NS = 1_000_000n
const BATCH = 10
const TOTAL = 1000

interface Script {
  /** Index of the batch the front end never sees. */
  drop?: number
  counters?: Counters[]
  pongs?: number[]
  /** Batches to hand over in the wrong order: pairs of indexes to swap. */
  swap?: [number, number]
}

/** Deps that replay a scripted event stream against a fake clock. */
function fakeDeps(script: Script) {
  let now = 10_000
  let frameT = now
  const factCbs: ((o: FactObservation) => void)[] = []
  const endedCbs: (() => void)[] = []
  const frameCbs: ((t: number) => void)[] = []
  const pongCbs: ((rtt: number) => void)[] = []
  const counters = [...(script.counters ?? [])]
  const calls: string[] = []

  const deps: StressDeps = {
    nowMs: () => now,
    counters: () => counters.shift() ?? { appDropped: 0, coreFactsDropped: 0 },
    onFacts: (cb) => {
      factCbs.push(cb)
      return () => factCbs.splice(factCbs.indexOf(cb), 1)
    },
    onEnded: (cb) => {
      endedCbs.push(cb)
      return () => endedCbs.splice(endedCbs.indexOf(cb), 1)
    },
    onFrame: (cb) => {
      frameCbs.push(cb)
      return () => frameCbs.splice(frameCbs.indexOf(cb), 1)
    },
    onPong: (cb) => {
      pongCbs.push(cb)
      return () => pongCbs.splice(pongCbs.indexOf(cb), 1)
    },
    start: async () => {
      calls.push('start')
      const order = Array.from({ length: TOTAL / BATCH }, (_, i) => i)
      if (script.swap) {
        const [a, b] = script.swap
        ;[order[a], order[b]] = [order[b]!, order[a]!]
      }
      // One batch per 10 ms of fake time; each takes 2 ms on the pipe, 1 ms
      // to cross the bridge and 4 ms to reach a frame.
      for (const idx of order) {
        now += 10
        if (idx === script.drop) continue
        const sentMs = BigInt(now)
        factCbs.forEach((cb) =>
          cb({
            seqs: Array.from({ length: BATCH }, (_, k) => BigInt(idx * BATCH + k)),
            sentUnixNs: sentMs * NS,
            receivedUnixNs: (sentMs + 2n) * NS,
            forwardedUnixNs: (sentMs + 3n) * NS,
            bytes: 100,
            arrivedMs: now + 4,
            appliedMs: now + 8,
          }),
        )
        // Frames come every 10 ms, except one long frame in every ten.
        frameT += order.indexOf(idx) % 10 === 9 ? 40 : 10
        frameCbs.forEach((cb) => cb(frameT))
      }
      script.pongs?.forEach((rtt) => pongCbs.forEach((cb) => cb(rtt)))
      endedCbs.forEach((cb) => cb())
    },
    stop: async () => {
      calls.push('stop')
    },
  }
  return { deps, calls }
}

const level: Level = { factsPerSec: 1000, factBytes: 128, seconds: 1 }
const opts = { settleMs: 0, endGraceMs: 50 }

describe('runLevel', () => {
  it('reports the facts of a dropped batch as missing', async () => {
    const { deps } = fakeDeps({ drop: 40 })
    const r = await runLevel(level, deps, opts)
    expect(r.missing).toBe(BATCH)
    expect(r.outOfOrder).toBe(0)
  })

  it('reports nothing missing when every batch arrives', async () => {
    const { deps } = fakeDeps({})
    const r = await runLevel(level, deps, opts)
    expect(r.missing).toBe(0)
  })

  it('counts a batch that arrives late as out of order and not missing', async () => {
    const { deps } = fakeDeps({ swap: [10, 11] })
    const r = await runLevel(level, deps, opts)
    expect(r.missing).toBe(0)
    expect(r.outOfOrder).toBe(BATCH)
  })

  it('reports the app and core drops that happened during the level', async () => {
    const { deps } = fakeDeps({
      counters: [
        { appDropped: 4, coreFactsDropped: 100 },
        { appDropped: 11, coreFactsDropped: 130 },
      ],
    })
    const r = await runLevel(level, deps, opts)
    expect(r.appDropped).toBe(7)
    expect(r.coreFactsDropped).toBe(30)
  })

  it('measures each stage of the path per batch', async () => {
    const { deps } = fakeDeps({ pongs: [1.5, 2.5, 9] })
    const r = await runLevel(level, deps, opts)
    expect(r.pipeMs).toMatchObject({ p50: 2, max: 2, n: TOTAL / BATCH })
    expect(r.tauriMs).toMatchObject({ p50: 1, max: 1 })
    expect(r.paintMs).toMatchObject({ p50: 4, max: 4 })
    expect(r.pongRttMs).toMatchObject({ n: 3, p50: 2.5, max: 9 })
  })

  it('derives rates and frame timing', async () => {
    const { deps } = fakeDeps({})
    const r = await runLevel(level, deps, opts)
    // 100 batches of 10 facts, 10 ms apart, so about 1000 facts per second.
    expect(r.factsPerSec.p50).toBeGreaterThan(900)
    expect(r.factsPerSec.p50).toBeLessThan(1100)
    expect(r.bytesPerSec.p50).toBeGreaterThan(9000)
    expect(r.fps).toBeGreaterThan(0)
    expect(r.frameMsP99).toBeGreaterThan(0)
  })

  it('stops the source when the end never comes', async () => {
    const { deps, calls } = fakeDeps({})
    deps.onEnded = () => () => {}
    const r = await runLevel({ ...level, seconds: 0 }, deps, opts)
    expect(calls).toEqual(['start', 'stop'])
    expect(r.missing).toBe(0)
  })
})
