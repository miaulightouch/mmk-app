import { describe, expect, it } from 'vitest'
import {
  runLevel,
  stressBusy,
  untilRunning,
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
  /** Batches to hand over in the wrong order: a pair of indexes to swap. */
  swap?: [number, number]
  /** Send only this many batches, then report an interruption instead of the end. */
  interruptAfter?: number
  /** Never report the end. */
  noEnd?: boolean
  /** The system clock stepped by this many ms while these batches were in flight;
   * the app flags them and their pipe stamps are wrong by the step. */
  step?: { ms: number; fromBatch: number; toBatch: number }
}

/** Deps that replay a scripted event stream against a fake clock. */
function fakeDeps(script: Script) {
  let now = 10_000
  let frameT = now
  const factCbs: ((o: FactObservation) => void)[] = []
  const endedCbs: (() => void)[] = []
  const interruptCbs: (() => void)[] = []
  const frameCbs: ((t: number) => void)[] = []
  const pongCbs: ((rtt: number) => void)[] = []
  const counters = [...(script.counters ?? [])]
  const calls: string[] = []

  const deps: StressDeps = {
    perfMs: () => now,
    calibrate: async () => {
      calls.push('calibrate')
    },
    counters: () => counters.shift() ?? { appDropped: 0, coreFactsDropped: 0, clockSteps: 0 },
    onFacts: (cb) => {
      factCbs.push(cb)
      return () => factCbs.splice(factCbs.indexOf(cb), 1)
    },
    onEnded: (cb) => {
      endedCbs.push(cb)
      return () => endedCbs.splice(endedCbs.indexOf(cb), 1)
    },
    onInterrupted: (cb) => {
      interruptCbs.push(cb)
      return () => interruptCbs.splice(interruptCbs.indexOf(cb), 1)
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
      let order = Array.from({ length: TOTAL / BATCH }, (_, i) => i)
      if (script.swap) {
        const [a, b] = script.swap
        ;[order[a], order[b]] = [order[b]!, order[a]!]
      }
      if (script.interruptAfter !== undefined) order = order.slice(0, script.interruptAfter)
      // One batch per 10 ms of fake time; each takes 2 ms on the pipe, 1 ms
      // to cross the bridge and 4 ms to reach a frame.
      for (const [pos, idx] of order.entries()) {
        now += 10
        if (idx === script.drop) continue
        const hit = script.step && idx >= script.step.fromBatch && idx < script.step.toBatch
        // A batch caught by the step carries a send time on the other timeline.
        const sentMs = BigInt(now) - (hit ? BigInt(script.step!.ms) : 0n)
        factCbs.forEach((cb) =>
          cb({
            seqs: Array.from({ length: BATCH }, (_, k) => BigInt(idx * BATCH + k)),
            sentUnixNs: sentMs * NS,
            receivedUnixNs: (BigInt(now) + 2n) * NS,
            forwardedMonoNs: BigInt(now + 3) * NS,
            clockSuspect: hit === true,
            bytes: 100,
            arrivedMonoNs: BigInt(now + 4) * NS,
            arrivedPerfMs: now + 4,
            appliedPerfMs: now + 8,
          }),
        )
        // Frames come every 10 ms, except one long frame in every ten.
        frameT += pos % 10 === 9 ? 40 : 10
        frameCbs.forEach((cb) => cb(frameT))
      }
      script.pongs?.forEach((rtt) => pongCbs.forEach((cb) => cb(rtt)))
      if (script.interruptAfter !== undefined) interruptCbs.forEach((cb) => cb())
      else if (!script.noEnd) endedCbs.forEach((cb) => cb())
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
    expect(r.factsReceived).toBe(TOTAL - BATCH)
  })

  it('reports a clean level as ended with every fact received', async () => {
    const { deps } = fakeDeps({})
    const r = await runLevel(level, deps, opts)
    expect(r.missing).toBe(0)
    expect(r.ended).toBe(true)
    expect(r.interrupted).toBe(false)
    expect(r.factsReceived).toBe(r.factsExpected)
    expect(r.factsExpected).toBe(TOTAL)
    expect(r.clockStepsSeen).toBe(0)
    expect(r.samplesExcluded).toBe(0)
    expect(r.negativeSamples).toBe(0)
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
        { appDropped: 4, coreFactsDropped: 100, clockSteps: 0 },
        { appDropped: 11, coreFactsDropped: 130, clockSteps: 0 },
      ],
    })
    const r = await runLevel(level, deps, opts)
    expect(r.appDropped).toBe(7)
    expect(r.coreFactsDropped).toBe(30)
    expect(r.interrupted).toBe(false)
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

  it('flags a level whose core restarted midway', async () => {
    const { deps, calls } = fakeDeps({ interruptAfter: 30 })
    // The restarted session counts from zero again.
    deps.counters = (() => {
      const seen = [
        { appDropped: 9, coreFactsDropped: 50, clockSteps: 0 },
        { appDropped: 1, coreFactsDropped: 0, clockSteps: 0 },
      ]
      return () => seen.shift()!
    })()
    const started = Date.now()
    const r = await runLevel({ ...level, seconds: 60 }, deps, { settleMs: 0, endGraceMs: 60_000 })
    // It does not wait out the level once the interruption is known.
    expect(Date.now() - started).toBeLessThan(2000)
    expect(r.interrupted).toBe(true)
    expect(r.ended).toBe(false)
    expect(r.factsReceived).toBe(30 * BATCH)
    expect(r.factsReceived).toBeLessThan(r.factsExpected)
    expect(calls).toEqual(['calibrate', 'start', 'stop'])
    // The lower end counters are reported, not clamped to nothing.
    expect(r.appDropped).toBe(1)
  })

  it('flags a counter that went backwards even if no state change was seen', async () => {
    const { deps } = fakeDeps({
      counters: [
        { appDropped: 5, coreFactsDropped: 0, clockSteps: 0 },
        { appDropped: 2, coreFactsDropped: 0, clockSteps: 0 },
      ],
    })
    const r = await runLevel(level, deps, opts)
    expect(r.interrupted).toBe(true)
    expect(r.ended).toBe(true)
  })

  it('reports a level that times out as not ended and stops the source', async () => {
    const { deps, calls } = fakeDeps({ noEnd: true })
    const r = await runLevel({ ...level, seconds: 0 }, deps, opts)
    expect(calls).toEqual(['calibrate', 'start', 'stop'])
    expect(r.ended).toBe(false)
    expect(r.interrupted).toBe(false)
  })

  for (const [name, stepMs] of [
    ['backward', -5000],
    ['forward', 5000],
  ] as const) {
    it(`leaves out the samples a ${name} 5000 ms clock step straddles and keeps the rest`, async () => {
      const { deps } = fakeDeps({
        step: { ms: stepMs, fromBatch: 40, toBatch: 43 },
        counters: [
          { appDropped: 0, coreFactsDropped: 0, clockSteps: 0 },
          { appDropped: 0, coreFactsDropped: 0, clockSteps: 1 },
        ],
      })
      const r = await runLevel(level, deps, opts)
      expect(r.clockStepsSeen).toBe(1)
      expect(r.samplesExcluded).toBe(3)
      // Every other pipe sample is exactly the real 2 ms; nothing was clamped.
      expect(r.pipeMs).toMatchObject({ p50: 2, p99: 2, max: 2, n: TOTAL / BATCH - 3 })
      expect(r.negativeSamples).toBe(0)
      // The bridge and the page are on monotonic clocks: all samples stay.
      expect(r.tauriMs).toMatchObject({ p50: 1, max: 1, n: TOTAL / BATCH })
      expect(r.paintMs).toMatchObject({ p50: 4, max: 4, n: TOTAL / BATCH })
      // The facts themselves still count.
      expect(r.factsReceived).toBe(TOTAL)
      expect(r.interrupted).toBe(false)
    })
  }

  it('recalibrates the clocks before it starts', async () => {
    const { deps, calls } = fakeDeps({})
    await runLevel(level, deps, opts)
    expect(calls).toEqual(['calibrate', 'start'])
  })

  it('counts a negative sample instead of hiding it', async () => {
    const { deps } = fakeDeps({})
    const real = deps.onFacts
    deps.onFacts = (cb) => real((o) => cb({ ...o, arrivedMonoNs: o.forwardedMonoNs - 1_000_000n }))
    const r = await runLevel(level, deps, opts)
    expect(r.negativeSamples).toBe(TOTAL / BATCH)
    expect(r.tauriMs.max).toBe(-1)
  })
  it('is busy while it runs and free afterwards', async () => {
    const { deps } = fakeDeps({})
    expect(stressBusy.value).toBe(false)
    const run = runLevel(level, deps, opts)
    expect(stressBusy.value).toBe(true)
    await run
    expect(stressBusy.value).toBe(false)
  })
})

describe('untilRunning', () => {
  it('resolves at once when the core is already running', async () => {
    const core = { state: { kind: 'Running' } } as unknown as Parameters<typeof untilRunning>[0]
    await expect(untilRunning(core, 1000)).resolves.toBe(true)
  })

  it('gives up when the core never runs', async () => {
    const core = { state: { kind: 'Starting' } } as unknown as Parameters<typeof untilRunning>[0]
    await expect(untilRunning(core, 20)).resolves.toBe(false)
  })
})
