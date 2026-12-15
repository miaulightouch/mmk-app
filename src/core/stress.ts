import { computed, ref, watch } from 'vue'
import * as client from './client'
import { clock } from './clock'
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
  /** When the core sent the batch (ns, system time; for the pipe time only). */
  sentUnixNs: bigint
  /** When the app's reader thread got it (system time). */
  receivedUnixNs: bigint
  /** When the app handed it to the webview, on the app's monotonic clock. */
  forwardedMonoNs: bigint
  /** The system clock stepped around this batch: its pipe time is not valid. */
  clockSuspect: boolean
  bytes: number
  /** When the page got the message, on the app's monotonic clock. */
  arrivedMonoNs: bigint
  /** The same moment on the page clock (performance.now()). */
  arrivedPerfMs: number
  /** When the page applied the batch, on the page clock. */
  appliedPerfMs: number
}

export interface Counters {
  /** Facts the app dropped because the front end was too slow. */
  appDropped: number
  /** Facts the core dropped before sending. */
  coreFactsDropped: number
  /** Steps of the system clock the app has seen this session. */
  clockSteps: number
}

/** What a level needs from the app; the real one is `realDeps`. */
export interface StressDeps {
  /** The page clock in ms (`performance.now()`), for intervals inside the page. */
  perfMs(): number
  /** Lines the page clock up with the app's again. */
  calibrate(): Promise<void>
  /** Starts the synthetic source for a level. */
  start(level: Level): Promise<void>
  /** Stops it again. */
  stop(): Promise<void>
  /** Cumulative counters of the current core session. */
  counters(): Counters
  onFacts(cb: (o: FactObservation) => void): () => void
  /** Called when the source says it is done. */
  onEnded(cb: () => void): () => void
  /** Called when the core stops running or a new session begins. */
  onInterrupted(cb: () => void): () => void
  /** Called on every animation frame with its page-clock time in ms. */
  onFrame(cb: (ms: number) => void): () => void
  /** Called with the round trip of each new pong, in ms. */
  onPong(cb: (rttMs: number) => void): () => void
}

export interface LevelResult {
  level: Level
  /** True only if the source's end arrived for this level. */
  ended: boolean
  /** The core restarted or a counter went backwards during the level. */
  interrupted: boolean
  factsReceived: number
  factsExpected: number
  /** Steps of the system clock during the level. */
  clockStepsSeen: number
  /** Pipe samples left out because a clock step made them untrustworthy. */
  samplesExcluded: number
  /** Latency samples below 0 that are still in the figures; a bug if not 0. */
  negativeSamples: number
  pipeMs: Percentiles
  tauriMs: Percentiles
  paintMs: Percentiles
  fps: number
  frameMsP99: number
  factsPerSec: Percentiles
  bytesPerSec: Percentiles
  missing: number
  outOfOrder: number
  /** Drops during the level; after an interruption, the new session's count. */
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
  let last = -Infinity
  for (const p of points) if (p.at > last) last = p.at
  const whole = Math.floor((last - t0) / 1000)
  if (whole < 1) {
    let total = 0
    for (const p of points) total += p.amount
    return [(total * 1000) / Math.max(1, last - t0)]
  }
  const buckets = Array.from({ length: whole }, () => 0)
  for (const p of points) {
    const i = Math.floor((p.at - t0) / 1000)
    if (i >= 0 && i < whole) buckets[i]! += p.amount
  }
  return buckets
}

/** Levels being run now, and a number that tells one run's facts from another's. */
const levelsRunning = ref(0)
const autoRunning = ref(false)
export const levelSerial = ref(0)
/** True while a level or the automatic run is going; the panel waits for it. */
export const stressBusy = computed(() => levelsRunning.value > 0 || autoRunning.value)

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
  let excluded = 0
  let negative = 0
  let received = 0
  let interrupted = false
  // Frames and facts count only while the level is on, not during the waits.
  let active = true
  // Nothing is clamped: a latency below 0 stays in the figures, counted, as the
  // sign of a bug. Steps of the system clock are kept out by the app instead.
  const keep = (list: number[], v: number) => {
    if (v < 0) negative += 1
    list.push(v)
  }

  let ended!: () => void
  let interrupt!: () => void
  const endedP = new Promise<'ended'>((resolve) => {
    ended = () => resolve('ended')
  })
  const interruptedP = new Promise<'interrupted'>((resolve) => {
    interrupt = () => {
      interrupted = true
      resolve('interrupted')
    }
  })
  const offs = [
    deps.onFacts((o) => {
      // A batch the core did not stamp has no pipe time. One that a step of the
      // system clock straddles has a wrong one, and is left out.
      if (o.sentUnixNs > 0n) {
        if (o.clockSuspect) excluded += 1
        else keep(pipe, ms(o.receivedUnixNs - o.sentUnixNs))
      }
      // Both stamps are on the app's monotonic clock.
      keep(tauri, ms(o.arrivedMonoNs - o.forwardedMonoNs))
      paint.push(o.appliedPerfMs - o.arrivedPerfMs)
      factPoints.push({ at: o.appliedPerfMs, amount: o.seqs.length })
      bytePoints.push({ at: o.appliedPerfMs, amount: o.bytes })
      received += o.seqs.length
      for (const s of o.seqs) seq.observe(s)
    }),
    deps.onEnded(ended),
    deps.onInterrupted(interrupt),
    deps.onFrame((t) => {
      if (active) frames.push(t)
    }),
    deps.onPong((r) => rtt.push(r)),
  ]
  levelsRunning.value += 1
  levelSerial.value += 1
  try {
    // The offset between the page and the app clocks may have moved.
    await deps.calibrate().catch(() => {})
    const base = deps.counters()
    const t0 = deps.perfMs()
    await deps.start(level)
    let timer: ReturnType<typeof setTimeout> | undefined
    const timeout = new Promise<'timeout'>((resolve) => {
      timer = setTimeout(() => resolve('timeout'), level.seconds * 1000 + endGraceMs)
    })
    const how = await Promise.race([endedP, interruptedP, timeout])
    clearTimeout(timer)
    active = false
    if (how !== 'ended') {
      // After a restart there may be nothing to stop; that is not an error here.
      await deps.stop().catch(() => {})
    }
    if (settleMs > 0) await sleep(settleMs)
    const end = deps.counters()
    const backwards =
      end.appDropped < base.appDropped ||
      end.coreFactsDropped < base.coreFactsDropped ||
      end.clockSteps < base.clockSteps
    if (backwards) interrupted = true
    // A counter that went backwards belongs to a new session: report its value.
    const delta = (e: number, b: number) => (e < b ? e : e - b)
    const intervals = frames.slice(1).map((t, i) => t - frames[i]!)
    const span = frames.length > 1 ? frames[frames.length - 1]! - frames[0]! : 0
    return {
      level,
      ended: how === 'ended',
      interrupted,
      factsReceived: received,
      factsExpected: level.factsPerSec * level.seconds,
      clockStepsSeen: delta(end.clockSteps, base.clockSteps),
      samplesExcluded: excluded,
      negativeSamples: negative,
      pipeMs: percentiles(pipe),
      tauriMs: percentiles(tauri),
      paintMs: percentiles(paint),
      fps: span > 0 ? ((frames.length - 1) * 1000) / span : 0,
      frameMsP99: percentiles(intervals).p99,
      factsPerSec: percentiles(perSecond(factPoints, t0)),
      bytesPerSec: percentiles(perSecond(bytePoints, t0)),
      missing: Number(seq.missing),
      outOfOrder: seq.outOfOrder,
      appDropped: delta(end.appDropped, base.appDropped),
      coreFactsDropped: delta(end.coreFactsDropped, base.coreFactsDropped),
      pongRttMs: percentiles(rtt),
    }
  } finally {
    levelsRunning.value -= 1
    for (const off of offs) off()
  }
}

type CoreStore = ReturnType<typeof useCoreStore>

/** The real deps, built on the app-wide store; nothing subscribes again. */
export function realDeps(core: CoreStore): StressDeps {
  return {
    perfMs: () => performance.now(),
    calibrate: () => clock.calibrate(),
    async start(level) {
      await core.startSynthetic(level)
      if (core.lastError) throw new Error(core.lastError)
    },
    async stop() {
      await core.stop()
    },
    counters() {
      const s = core.state
      if (s?.kind !== 'Running') return { appDropped: 0, coreFactsDropped: 0, clockSteps: 0 }
      return {
        appDropped: s.app_dropped,
        coreFactsDropped: s.status?.facts_dropped ?? 0,
        clockSteps: s.clock_steps,
      }
    },
    onFacts: (cb) => core.onFacts(cb),
    onEnded(cb) {
      return watch(
        () => core.captureEnded,
        (v) => v && cb(),
        { flush: 'sync' },
      )
    },
    onInterrupted(cb) {
      // Anything but Running mid-level means the core went away or restarted.
      return watch(
        () => core.state,
        (s) => s?.kind !== 'Running' && cb(),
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
export function untilRunning(core: CoreStore, limitMs: number): Promise<boolean> {
  if (core.state?.kind === 'Running') return Promise.resolve(true)
  return new Promise((resolve) => {
    // Both are set before either callback can run, which is always later.
    const done = (ok: boolean) => {
      stop()
      clearTimeout(timer)
      resolve(ok)
    }
    const timer = setTimeout(() => done(false), limitMs)
    const stop = watch(
      () => core.state,
      (s) => s?.kind === 'Running' && done(true),
      { flush: 'sync' },
    )
  })
}

/**
 * If the app was started with a stress configuration, runs every level and
 * hands the result over; the app then exits (with a failure code if the result
 * carries an error). False if there was nothing to do.
 */
export async function runAuto(
  core: CoreStore,
  showPanel: () => Promise<unknown> = async () => {},
): Promise<boolean> {
  let config: Awaited<ReturnType<typeof client.stressConfig>>
  try {
    config = await client.stressConfig()
  } catch (e) {
    console.error('stress_config failed', e)
    return false
  }
  if (!config) return false
  autoRunning.value = true
  const results: LevelResult[] = []
  let error = ''
  try {
    if (!(await untilRunning(core, 30_000))) throw new Error('the core did not reach Running')
    // The page that shows the fact list must be up before the load starts.
    await showPanel()
    await sleep(500)
    const deps = realDeps(core)
    for (const level of config.levels) results.push(await runLevel(level, deps))
    const bad = results.findIndex((r) => !r.ended || r.interrupted)
    if (bad >= 0) error = `level ${bad} did not finish cleanly`
  } catch (e) {
    error = String(e)
  }
  try {
    await client.stressFinish(JSON.stringify({ levels: results, error }, null, 2))
  } catch (e) {
    // The app side exits with a failure when it cannot write; nothing more to do.
    console.error('stress_finish failed', e)
  }
  return true
}
