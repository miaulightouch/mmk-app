// Parts drawn the same way by every time chart: the grid and its labels, targets broken, skill-use lanes.
import { compact, dur } from '@/lib/format'
import { t as text } from '@/lib/i18n'
import { alpha, type Theme } from '@/lib/theme'

/** Plot area, CSS px. */
export interface Plot {
  left: number
  right: number
  top: number
  height: number
}

/** Horizontal grid lines with the values at the left, from `max` at the top to `min` (0 unless zoomed in). */
export function drawYGrid(ctx: CanvasRenderingContext2D, p: Plot, max: number, rows: number, t: Theme, min = 0) {
  ctx.font = t.numFont
  ctx.fillStyle = t.muted
  ctx.strokeStyle = t.grid
  ctx.lineWidth = 1
  ctx.textAlign = 'right'
  ctx.textBaseline = 'middle'
  for (let k = 0; k <= rows; k++) {
    const y = p.top + (p.height * k) / rows
    ctx.beginPath()
    ctx.moveTo(p.left, Math.round(y) + 0.5)
    ctx.lineTo(p.right, Math.round(y) + 0.5)
    ctx.stroke()
    ctx.fillText(compact(min + (max - min) * (1 - k / rows)), p.left - 6, y)
  }
}

/** Round label intervals, seconds. Past the last, whole multiples of it. */
const EVERY = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600]

/**
 * Seconds between time labels: the shortest round interval whose labels, `labelW` px wide, are at least `gap` px apart
 * at `pxPerSec`.
 */
export function labelEvery(pxPerSec: number, labelW: number, gap: number) {
  const secs = (labelW + gap) / pxPerSec
  const last = EVERY[EVERY.length - 1]!
  return EVERY.find((s) => s >= secs) ?? Math.ceil(secs / last) * last
}

/**
 * Times along the bottom (at `y`) within `from`..`to`, a round number of seconds apart: as close as the widest label
 * allows with a label's width free between neighbours, so how many fit follows the plot's width and zoom.
 */
export function drawXLabels(ctx: CanvasRenderingContext2D, from: number, to: number, X: (t: number) => number, y: number, t: Theme) {
  ctx.font = t.numFont
  ctx.fillStyle = t.muted
  ctx.textAlign = 'center'
  ctx.textBaseline = 'top'
  // Labels only get longer with time, so the last is the widest.
  const w = ctx.measureText(dur(to)).width
  const every = labelEvery(X(1) - X(0), w, w)
  for (let s = Math.ceil(from / every) * every; s <= to; s += every) ctx.fillText(dur(s), X(s), y)
}

/** A dashed line at each target broken within `from`..`to`, and 破 by it (one for lines too close together). */
export function drawBreaks(ctx: CanvasRenderingContext2D, breaks: [number, unknown][], from: number, to: number, X: (t: number) => number, p: Plot, t: Theme) {
  ctx.strokeStyle = alpha(t.bad, 0.6)
  ctx.fillStyle = t.bad
  ctx.lineWidth = 1
  ctx.setLineDash([3, 3])
  ctx.textBaseline = 'top'
  ctx.font = t.uiFont
  // 破 once per cluster: not where it would overlap the last one.
  const mark = text('chart.breakMark')
  const w = ctx.measureText(mark).width + 4
  // Right of its line, or left of it where it would run past the plot's right edge.
  let last = -Infinity
  for (const [s] of breaks) {
    if (s < from - 1 || s > to + 1) continue
    const x = Math.round(X(s)) + 0.5
    ctx.beginPath()
    ctx.moveTo(x, p.top)
    ctx.lineTo(x, p.top + p.height)
    ctx.stroke()
    if (x - last < w) continue
    const flip = x + w > p.right
    ctx.textAlign = flip ? 'right' : 'left'
    ctx.fillText(mark, flip ? x - 2 : x + 2, p.top)
    last = x
  }
  ctx.setLineDash([])
}

/** Width of a skill-use tick at `pxPerSec`. */
export const tickWidth = (pxPerSec: number, per: number) => Math.max(2, Math.min(3, pxPerSec / per))

/** A lane's background, `h` px tall at `y`. */
export function drawLane(ctx: CanvasRenderingContext2D, p: Plot, y: number, h: number, bg: string) {
  ctx.fillStyle = bg
  ctx.fillRect(p.left, y, p.right - p.left, h)
}

/** Skill-use ticks within `from`..`to` on a lane `h` px tall at `y`. */
export function drawTicks(ctx: CanvasRenderingContext2D, uses: { t: number }[], color: string, from: number, to: number, X: (t: number) => number, y: number, h: number, tw: number) {
  ctx.fillStyle = color
  for (const { t } of uses) if (t >= from - 1 && t <= to + 1) ctx.fillRect(X(t) - tw / 2, y, tw, h)
}
