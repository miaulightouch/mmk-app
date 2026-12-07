// The seconds the DPS chart shows, for it and for the charts drawn alongside it (the summary cards'
// lines), whether or not the chart itself is on screen.
//
// A second has a fixed width in pixels (`scale`), whatever the fight's length; the view grows from the
// left and scrolls once it fills the plot, following the latest point unless scrolled back (`offset`).
// A live fight's right edge follows the clock between updates, until FOLLOW_MAX past our last hit.
//
// Zooming and moving are worked out as on the analysis page's charts (lib/chart/view.ts): the seconds shown are
// a time view there, and only kept here as a width per second and how far back from the latest.
import { defineStore } from 'pinia'
import { ref, shallowRef, watch } from 'vue'
import { panView, zoomView, type TimeView } from '@/lib/chart/view'
import { usePersisted } from '@/lib/persisted'
import { useMeterStore } from '@/stores/meter'

/** Width of one second, in CSS px: by default, and the zoom limits. */
export const SCALE = 32
const MIN_SCALE = 1
const FOLLOW_MAX = 3
/** Plot width (CSS px) assumed while no DPS chart is on screen. */
const DEFAULT_WIDTH = 480
/** Change (CSS px) worth redrawing for. */
const MOVE_MIN = 0.25

export interface ChartWindow {
  /** Seconds at the left and right edge. */
  from: number
  to: number
  /** Live: points finished so far (later ones are not drawn yet); null otherwise. */
  full: number | null
  /** Seconds out of view to the left. */
  hidden: number
  /** Seconds the chart spans. */
  span: number
  /** Width of a second, CSS px. */
  scale: number
}

export const useChartViewStore = defineStore('chartView', () => {
  const meter = useMeterStore()
  /** Width of one second (px); kept across fights until reset. */
  const scale = usePersisted('mmk.chartScale', SCALE)
  /** Seconds scrolled back from the latest; 0 follows the fight. */
  const offset = ref(0)
  /** The DPS chart's plot width (CSS px), while it is on screen. */
  const plotWidth = ref<number | null>(null)
  const win = shallowRef<ChartWindow | null>(null)

  let lastEnd = 0
  let lastEndAt = 0
  let shownEnd = 0
  let lastSpan = 0
  watch(
    () => meter.view,
    (v, old) => {
      if (v && (v.id !== old?.id || v.duration !== lastEnd)) {
        // A different fight starts at its latest second, at the same scale.
        if (v.id !== old?.id) shownEnd = offset.value = 0
        lastEnd = v.duration
        lastEndAt = performance.now()
      }
      schedule()
    },
  )
  watch([scale, offset, plotWidth], schedule)

  /** Seconds the live chart should end at now, or null when not following a live fight. */
  function liveEnd() {
    const v = meter.view
    if (!v || !v.hits || meter.viewingId !== null) return null
    const e = lastEnd + Math.min((performance.now() - lastEndAt) / 1000, FOLLOW_MAX)
    shownEnd = Math.max(shownEnd, e)
    return shownEnd
  }

  /** Seconds the chart spans: to the live edge when following a fight, else to its last point. */
  function span(live = liveEnd()) {
    const v = meter.view
    const s = v?.step || 1
    return live !== null ? Math.max(0, live - s) : (v?.timeline.length ?? 0) * s
  }

  const width = () => plotWidth.value ?? DEFAULT_WIDTH

  /** The view for a plot `pw` px wide, now. */
  function compute(pw = width()): ChartWindow {
    const v = meter.view
    const s = v?.step || 1
    const live = liveEnd()
    const n = span(live)
    const vis = pw / scale.value
    const hidden = Math.max(0, n - vis)
    // Scrolled back: stay on the same seconds while the fight grows.
    let o = offset.value
    if (o > 0 && n > lastSpan) o += n - lastSpan
    lastSpan = n
    o = Math.min(Math.max(0, o), hidden)
    if (o !== offset.value) offset.value = o
    const from = Math.max(0, n - vis - o)
    // Live, only finished points are drawn, and the view ends one point behind the clock so the lines reach it.
    return { from, to: from + vis, full: live === null ? null : Math.floor(live / s), hidden, span: n, scale: scale.value }
  }

  let users = 0
  let frame = 0
  function schedule() {
    if (users && !frame) frame = requestAnimationFrame(update)
  }
  function update() {
    frame = 0
    const w = compute()
    const old = win.value
    const px = scale.value
    if (!old || Math.abs(old.from - w.from) * px > MOVE_MIN || Math.abs(old.to - w.to) * px > MOVE_MIN || old.full !== w.full || old.hidden !== w.hidden || old.scale !== w.scale) win.value = w
    // Keep moving while the live edge does.
    if (w.full !== null && offset.value === 0 && performance.now() - lastEndAt < FOLLOW_MAX * 1000) schedule()
  }

  /** Keep the view current while something shows it; call the returned function when done. */
  function use() {
    users++
    schedule()
    return () => {
      users--
      if (!users) {
        cancelAnimationFrame(frame)
        frame = 0
      }
    }
  }

  /** Show `v` in a plot `pw` px wide, of a fight `n` seconds long so far. */
  function show(v: TimeView, pw: number, n: number) {
    scale.value = pw / (v[1] - v[0])
    offset.value = Math.max(0, n - v[1])
  }

  /** Scroll by `px` (positive: back in time). */
  function pan(px: number) {
    const pw = width()
    const w = compute(pw)
    const v = panView([w.from, w.to], w.span, -px / scale.value)
    if (v) show(v, pw, w.span)
  }

  /** Zoom by `factor` around `x` px into a plot `pw` px wide; out as far as MIN_SCALE px a second. */
  function zoom(factor: number, x: number, pw: number) {
    const w = compute(pw)
    x = Math.min(Math.max(x, 0), pw)
    show(zoomView([w.from, w.to], w.span, factor, w.from + x / scale.value, pw / MIN_SCALE), pw, w.span)
  }

  function reset() {
    offset.value = 0
    scale.value = SCALE
  }

  return { scale, offset, plotWidth, win, use, pan, zoom, reset }
})
