// A saved fight played again by one viewer, on a clock of its own: the viewer keeps the time and speed and
// asks the backend for the fight as it stood then, a few times a second. Nothing it does reaches the live
// fight, the app's window or other viewers.
import { ref } from 'vue'
import { asMsg } from '@/lib/i18n'
import type { MeterView, Msg, ReplayFrame } from '@/types'
import { report } from '@/lib/report'

/** How often the fight is asked for while it plays. */
export const REPLAY_EVERY_MS = 250
/** A time past any fight's end: the backend answers with the fight as it ends. */
const AT_END = 1e9

/** A saved fight being played again. */
export interface Replay {
  id: number
  /** Times its pace. */
  speed: number
  /** Seconds in. */
  at: number
  /** Seconds it lasts; null until known. */
  end: number | null
  playing: boolean
  /** Why it could not be played. */
  error: Msg | null
}

/** `fetch` gives the fight at a time; `show` gets each view (null when a replay starts). */
export function useReplayClock(
  fetch: (id: number, at: number) => Promise<ReplayFrame>,
  show: (v: MeterView | null) => void,
) {
  const replay = ref<Replay | null>(null)
  /** Bumped when the replay starts, ends or jumps: a frame asked for before is dropped. */
  let gen = 0
  let timer: ReturnType<typeof setInterval> | undefined
  let lastTick = 0
  /** A frame is on its way; another is asked for once it is back (with the time then), not alongside. */
  let fetching = false
  let again = false

  function stopClock() {
    clearInterval(timer)
    timer = undefined
  }
  function startClock() {
    stopClock()
    lastTick = performance.now()
    timer = setInterval(tick, REPLAY_EVERY_MS)
  }
  /** Drop what was asked for before. */
  function renew() {
    gen++
  }

  /** Ask for the fight at its time now. */
  async function frame() {
    const r = replay.value
    if (!r) return
    if (fetching) {
      again = true
      return
    }
    fetching = true
    const g = gen
    try {
      const f = await fetch(r.id, r.at)
      if (g !== gen || replay.value !== r) return
      show(f.view)
      r.end = f.end
      // Opened at its end, before the end was known.
      if (r.at > f.end) r.at = f.end
      if (r.at >= f.end && r.playing) {
        r.at = f.end
        r.playing = false
        stopClock()
      }
    } catch (e) {
      if (g === gen && replay.value === r) {
        r.error = asMsg(e)
        r.playing = false
        stopClock()
      } else {
        // An earlier replay's frame: not shown, still said.
        report('replay frame')(e)
      }
    } finally {
      fetching = false
      if (again) {
        again = false
        void frame()
      }
    }
  }

  function tick() {
    const r = replay.value
    const now = performance.now()
    if (r?.playing) r.at = Math.min(r.at + ((now - lastTick) / 1000) * r.speed, r.end ?? Infinity)
    lastTick = now
    void frame()
  }

  /** Play saved fight `id` from its start at `speed` times its pace. */
  function play(id: number, speed = 1) {
    renew()
    replay.value = { id, speed, at: 0, end: null, playing: true, error: null }
    show(null)
    void frame()
    startClock()
  }

  /** Show saved fight `id` as it ends, paused: playing it starts from the start. */
  function open(id: number, speed = 1) {
    renew()
    replay.value = { id, speed, at: AT_END, end: null, playing: false, error: null }
    stopClock()
    void frame()
  }

  /** Pause, or go on (from the start again once it reached its end). */
  function togglePlay() {
    const r = replay.value
    if (!r) return
    if (r.playing) {
      r.playing = false
      stopClock()
      return
    }
    if (r.at >= (r.end ?? AT_END)) {
      renew()
      r.at = 0
    }
    r.playing = true
    r.error = null
    startClock()
  }

  function setSpeed(speed: number) {
    if (replay.value) replay.value.speed = speed
  }

  /** Jump to `at` seconds in. While dragging, only the latest time is asked for. */
  function seek(at: number) {
    const r = replay.value
    if (!r) return
    renew()
    r.at = Math.max(0, r.end === null ? at : Math.min(at, r.end))
    void frame()
  }

  function end() {
    renew()
    again = false
    stopClock()
    replay.value = null
  }

  return { replay, frame, open, play, togglePlay, setSpeed, seek, end }
}
