// The seconds a time chart shows, and the arithmetic of zooming into and moving along them, for every time chart.
// The analysis page's charts share one view (all of the fight, or a part zoomed into), so the hits and the skill uses
// show the stretch zoomed into on the DPS chart. The meter's DPS chart keeps a second at a fixed width and follows the
// fight (stores/chartView.ts): its view can be wider than the fight so far.
import { watch } from 'vue'

/** Seconds at the left and right edge. */
export type TimeView = readonly [number, number]

/** Fewest seconds shown. */
export const MIN_SPAN = 2

/** `v` (or all of `0..end`) zoomed by `factor` (over 1: in) around the second `at`, kept within the fight. Null when
 * that is all of the fight. With `widest`, the view may span up to that many seconds, the fight's length or not (a
 * chart that keeps its scale while the fight grows), and is never null. */
export function zoomView(v: TimeView | null, end: number, factor: number, at: number): TimeView | null
export function zoomView(v: TimeView | null, end: number, factor: number, at: number, widest: number): TimeView
export function zoomView(
  v: TimeView | null,
  end: number,
  factor: number,
  at: number,
  widest?: number,
): TimeView | null {
  const [a, z] = v ?? [0, end]
  const most = widest ?? end
  const span = Math.min(most, Math.max(Math.min(MIN_SPAN, most), (z - a) / factor))
  if (widest === undefined && span >= end - 1e-9) return null
  const k = z > a ? (at - a) / (z - a) : 0.5
  return clamp(at - k * span, span, end)
}

/** `v` moved `secs` later (negative: earlier), kept within the fight. */
export function panView(v: TimeView | null, end: number, secs: number): TimeView | null {
  if (!v) return null
  return clamp(v[0] + secs, v[1] - v[0], end)
}

/** A view wider than the fight starts at 0. */
function clamp(from: number, span: number, end: number): TimeView {
  const a = Math.min(Math.max(0, from), Math.max(0, end - span))
  return [a, a + span]
}

/** Values at the bottom and top edge of a chart zoomed in vertically; null: the chart's own scale. */
export type ValueView = readonly [number, number]

/** `v` (or all of `0..top`) zoomed by `factor` (over 1: in) around the value `at`, kept within `0..top` and no
 * narrower than a thousandth of it. Null when that is all of it. */
export function zoomValues(v: ValueView | null, top: number, factor: number, at: number): ValueView | null {
  const [a, z] = v ?? [0, top]
  const span = Math.min(top, Math.max(top / 1000, (z - a) / factor))
  if (span >= top * (1 - 1e-9)) return null
  const k = z > a ? (at - a) / (z - a) : 0.5
  return clampValues(at - k * span, span, top)
}

/** `v` moved `d` up (negative: down), kept within `0..top`. */
export function panValues(v: ValueView | null, top: number, d: number): ValueView | null {
  if (!v) return null
  return clampValues(v[0] + d, v[1] - v[0], top)
}

function clampValues(from: number, span: number, top: number): ValueView {
  const a = Math.min(Math.max(0, from), Math.max(0, top - span))
  return [a, a + span]
}

/** Mapping between values and y (CSS px) for a plot `height` px tall from `top`, showing `lo`..`hi`. */
export function valueAxis(lo: number, hi: number, top: number, height: number) {
  const span = Math.max(1e-9, hi - lo)
  return {
    lo,
    hi,
    Y: (v: number) => top + height - ((v - lo) / span) * height,
    V: (y: number) => lo + ((top + height - y) / height) * span,
    /** Values per px. */
    perPx: span / Math.max(1, height),
  }
}

/** Mapping between seconds and x (CSS px) for a plot from `left` to `right`. */
export function timeAxis(v: TimeView | null, end: number, left: number, right: number) {
  const [a, z] = v ?? [0, end]
  const w = Math.max(1, right - left)
  const span = Math.max(1e-9, z - a)
  return {
    from: a,
    to: z,
    X: (t: number) => left + ((t - a) / span) * w,
    T: (x: number) => a + ((x - left) / w) * span,
    /** Seconds per px. */
    perPx: span / w,
  }
}

/** The view as a chart sees it while a gesture runs: what it last asked for shows at once, though the page passes it
 * back only when it next updates (a pinch asks many times in between). */
export function useLocalView<V = TimeView>(get: () => V | null, set: (v: V | null) => void) {
  let mine: { v: V | null } | null = null
  watch(get, () => (mine = null))
  return {
    get: () => (mine ? mine.v : get()),
    set(v: V | null) {
      mine = { v }
      set(v)
    },
  }
}
