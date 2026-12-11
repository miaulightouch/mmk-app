/**
 * Turning the way we face on the minimap: the drawing keeps one angle that only ever grows or shrinks by the short way
 * round, so a turn from 350° to 10° goes 20° forward instead of 340° back (a transition from one angle to the next
 * takes the path between the two numbers it is given).
 */
import type { Fps } from '@/types'

const TURN = Math.PI * 2

/** The angle (radians) the same way as `next`, nearest to `prev`: `prev` plus the short way from it to `next`. */
export function turnTo(prev: number | null, next: number): number {
  if (prev == null || !Number.isFinite(prev)) return next
  const d = ((((next - prev) % TURN) + TURN * 1.5) % TURN) - TURN / 2
  return prev + d
}

/** The longest a turn is drawn over (ms): a heading that comes seldom jumps after this rather than drifting late. */
export const TURN_MAX_MS = 300

/**
 * How long to draw a turn over (ms): the time since the last heading came, so each turn ends about when the next one
 * comes and the marker moves steadily at whatever rate the game tells it; none for the first, at most `TURN_MAX_MS`.
 */
export function turnMs(lastAt: number | null, now: number): number {
  if (lastAt == null) return 0
  return Math.min(Math.max(now - lastAt, 0), TURN_MAX_MS)
}

/** The time between two of the panels' frames (ms) at the settings' rate (`OverlayConfig.fps`). */
export function frameMs(fps: Fps): number {
  return 1000 / Number(fps)
}

/** How early a frame's timer may fire and still draw that frame (ms). */
const EARLY_MS = 1

/** A turn of the wedge: from one angle to the next (radians), drawn from `at` (ms) over `ms`. */
export type Turn = { from: number; to: number; at: number; ms: number }

/**
 * Where a turn drawn frame by frame (every `frame` ms from its start, not at the screen's own rate) is at `now`: on
 * the line from `from` to `to`, at the last frame's time; `to` once it is over.
 */
export function turnAt(t: Turn, now: number, frame: number): number {
  const since = now - t.at
  if (t.ms <= 0 || since >= t.ms) return t.to
  // A timer set for the next frame can fire up to a millisecond early (its time is rounded), and that frame is meant.
  const shown = Math.floor((Math.max(since, 0) + EARLY_MS) / frame) * frame
  return t.from + ((t.to - t.from) * shown) / t.ms
}
