import { watch } from 'vue'
import * as client from './client'
import { percentiles, SeqTracker, type Percentiles } from './stats'
import type { useCoreStore } from '../stores/core'

export interface Level {
  factsPerSec: number
  factBytes: number
  seconds: number
}

/** One applied fact batch, with the clock readings taken along its path. */
export interface FactObservation {
  seqs: bigint[]
  /** When the core sent the batch (ns since the epoch, core clock). */
  sentUnixNs: bigint
  /** When the app's reader thread got it. */
  receivedUnixNs: bigint
  /** When the app handed it to the webview. */
  forwardedUnixNs: bigint
  bytes: number
  /** When the page got the message (ms since the epoch). */
  arrivedMs: number
  /** When the page applied it, in the frame that showed it. */
  appliedMs: number
}

export interface Counters {
  /** Facts the app dropped because the front end was too slow. */
  appDropped: number
  /** Facts the core dropped before sending. */
  coreFactsDropped: number
}

/** What a level needs from the app; the real one is `realDeps`. */
export interface StressDeps {
  /** The page's clock in ms since the epoch. */
  nowMs(): number
  /** Starts the synthetic source for a level. */
  start(level: Level): Promise<void>
  /** Stops it again. */
  stop(): Promise<void>
  /** Cumulative counters of the current core session. */
  counters(): Counters
  onFacts(cb: (o: FactObservation) => void): () => void
  /** Called when the source says it is done. */
  onEnded(cb: () => void): () => void
  /** Called on every animation frame with its time in ms. */
  onFrame(cb: (ms: number) => void): () => void
  /** Called with the round trip of each new pong, in ms. */
  onPong(cb: (rttMs: number) => void): () => void
}

export interface LevelResult {
  level: Level
  pipeMs: Percentiles
  tauriMs: Percentiles
  paintMs: Percentiles
  fps: number
  frameMsP99: number
  factsPerSec: Percentiles
  bytesPerSec: Percentiles
  missing: number
  outOfOrder: number
  appDropped: number
  coreFactsDropped: number
  pongRttMs: Percentiles
}

export interface RunOptions {
  /** How long to wait after the end for the last counters (ms). */
  settleMs?: number
  /** How long past the level's own length to wait for its end (ms). */
  endGraceMs?: number
}

const NS_PER_MS = 1_000_000

function ms(ns: bigint): number {
  return Number(ns) / NS_PER_MS
}

function sleep(t: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, t))
}

/** Per-second totals over the whole seconds of the run; a short run gives one rate. */
function perSecond(points: { at: number; amount: number }[], t0: number): number[] {
  if (points.length === 0) return []
  const last = Math.max(...points.map((p) => p.at))
  const whole = Math.floor((last - t0) / 1000)
  if (whole < 1) {
    const total = points.reduce((s, p) => s + p.amount, 0)
    return [(total * 1000) / Math.max(1, last - t0)]
  }
  const buckets = Array.from({ length: whole }, () => 0)
  for (const p of points) {
    const i = Math.floor((p.at - t0) / 1000)
    if (i < whole) buckets[i]! += p.amount
  }
  return buckets
}

/** Runs one level and measures what the front end saw. */
export async function runLevel(
  level: Level,
  deps: StressDeps,
  opts: RunOptions = {},
): Promise<LevelResult> {
  const settleMs = opts.settleMs ?? 1200
  const endGraceMs = opts.endGraceMs ?? 10_000
  const pipe: number[] = []
  const tauri: number[] = []
  const paint: number[] = []
  const rtt: number[] = []
  const frames: number[] = []
  const factPoints: { at: number; amount: number }[] = []
  const bytePoints: { at: number; amount: number }[] = []
  const seq = new SeqTracker()

  let ended!: () => void
  const endedP = new Promise<boolean>((resolve) => {
    ended = () => resolve(true)
  })
  const offs = [
    deps.onFacts((o) => {
      // A batch the core did not stamp has no pipe time.
      if (o.sentUnixNs > 0n) pipe.push(ms(o.receivedUnixNs - o.sentUnixNs))
      tauri.push(o.arrivedMs - ms(o.forwardedUnixNs))
      paint.push(o.appliedMs - o.arrivedMs)
      factPoints.push({ at: o.appliedMs, amount: o.seqs.length })
      bytePoints.push({ at: o.appliedMs, amount: o.bytes })
      for (const s of o.seqs) seq.observe(s)
    }),
    deps.onEnded(ended),
    deps.onFrame((t) => frames.push(t)),
    deps.onPong((r) => rtt.push(r)),
  ]
  try {
    const base = deps.counters()
    const t0 = deps.nowMs()
    await deps.start(level)
    const timeout = sleep(level.seconds * 1000 + endGraceMs).then(() => false)
    const done = await Promise.race([endedP, timeout])
    if (!done) await deps.stop()
    if (settleMs > 0) await sleep(settleMs)
    const end = deps.counters()
    const intervals = frames.slice(1).map((t, i) => t - frames[i]!)
    const span = frames.length > 1 ? frames[frames.length - 1]! - frames[0]! : 0
    return {
      level,
      pipeMs: percentiles(pipe),
      tauriMs: percentiles(tauri),
      paintMs: percentiles(paint),
      fps: span > 0 ? ((frames.length - 1) * 1000) / span : 0,
      frameMsP99: percentiles(intervals).p99,
      factsPerSec: percentiles(perSecond(factPoints, t0)),
      bytesPerSec: percentiles(perSecond(bytePoints, t0)),
      missing: Number(seq.missing),
      outOfOrder: seq.outOfOrder,
      appDropped: Math.max(0, end.appDropped - base.appDropped),
      coreFactsDropped: Math.max(0, end.coreFactsDropped - base.coreFactsDropped),
      pongRttMs: percentiles(rtt),
    }
  } finally {
    for (const off of offs) off()
  }
}

type CoreStore = ReturnType<typeof useCoreStore>

/** The real deps, built on the app-wide store; nothing subscribes again. */
export function realDeps(core: CoreStore): StressDeps {
  const wall = () => performance.timeOrigin + performance.now()
  return {
    nowMs: wall,
    async start(level) {
      await core.startSynthetic(level)
      if (core.lastError) throw new Error(core.lastError)
    },
    async stop() {
      await core.stop()
    },
    counters() {
      const s = core.state
      if (s?.kind !== 'Running') return { appDropped: 0, coreFactsDropped: 0 }
      return { appDropped: s.app_dropped, coreFactsDropped: s.status?.facts_dropped ?? 0 }
    },
    onFacts: (cb) => core.onFacts(cb),
    onEnded(cb) {
      return watch(
        () => core.captureEnded,
        (v) => v && cb(),
        { flush: 'sync' },
      )
    },
    onFrame(cb) {
      let id = 0
      let stopped = false
      const tick = (t: number) => {
        if (stopped) return
        id = requestAnimationFrame(tick)
        cb(t)
      }
      id = requestAnimationFrame(tick)
      return () => {
        stopped = true
        cancelAnimationFrame(id)
      }
    },
    onPong(cb) {
      return watch(
        () => core.state,
        (s, old) => {
          if (s?.kind !== 'Running' || s.rtt_ms === null) return
          if (old?.kind === 'Running' && old.last_pong_ms === s.last_pong_ms) return
          cb(s.rtt_ms)
        },
        { flush: 'sync' },
      )
    },
  }
}

/** Waits until the core is running, or gives up after `limitMs`. */
function untilRunning(core: CoreStore, limitMs: number): Promise<boolean> {
  return new Promise((resolve) => {
    const done = (ok: boolean) => {
      stop()
      clearTimeout(timer)
      resolve(ok)
    }
    const stop = watch(
      () => core.state,
      (s) => s?.kind === 'Running' && done(true),
      { immediate: true, flush: 'sync' },
    )
    const timer = setTimeout(() => done(false), limitMs)
  })
}

/**
 * If the app was started with a stress configuration, runs every level and
 * hands the result over; the app then exits. False if there was nothing to do.
 */
export async function runAuto(
  core: CoreStore,
  showPanel: () => Promise<unknown> = async () => {},
): Promise<boolean> {
  const config = await client.stressConfig()
  if (!config) return false
  const results: LevelResult[] = []
  let error = ''
  try {
    if (!(await untilRunning(core, 30_000))) throw new Error('the core did not reach Running')
    // The page that shows the fact list must be up before the load starts.
    await showPanel()
    await sleep(500)
    const deps = realDeps(core)
    for (const level of config.levels) results.push(await runLevel(level, deps))
  } catch (e) {
    error = String(e)
  }
  await client.stressFinish(JSON.stringify({ levels: results, error }, null, 2))
  return true
}
