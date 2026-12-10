<script setup lang="ts">
// DPS over the whole fight: the player in view's line and those ticked beside it, with our side's average per
// player dashed; for everyone, one line per player for the top few. Stretches where the player did no damage are shaded red (gray where nobody did); the best
// 10 seconds are marked; targets broken get 破. Dragging across picks a span of time for the rest of the
// page. The wheel or two fingers zoom (the view is the page's, shared with the other time charts); the values zoom
// too with the wheel over their axis (or with alt), and with two fingers spread up and down, a drag on their axis
// moving them. A double click or tap zooms back out, or drops the span. On touch, a tap shows values, and so does holding a finger and moving it
// (lib/chart/timeGestures.ts).
import { computed, ref, shallowRef, useTemplateRef, watch } from 'vue'
import ChartTip from '@/components/chart/ChartTip.vue'
import { drawBreaks, drawXLabels, drawYGrid } from '@/lib/chart/axes'
import { useCanvas } from '@/lib/chart/canvas'
import type { Tip } from '@/lib/chart/tip'
import { useTimeGestures } from '@/lib/chart/timeGestures'
import { panValues, panView, timeAxis, useLocalView, valueAxis, zoomValues, zoomView, type TimeView, type ValueView } from '@/lib/chart/view'
import { BEST_SECS, GAP_SECS, TEAM_LINES, gaps, perSecond, type Fight, type Span, type Who } from '@/lib/analysis'
import { compact, units } from '@/lib/format'
import { at, smoothPoints } from '@/lib/series'
import { alpha, theme } from '@/lib/theme'
import { useNamesStore } from '@/stores/names'
import { lang, t, t as text } from '@/lib/i18n'

const props = defineProps<{
  fight: Fight
  /** One player, or everyone (null). */
  who: Who | null
  /** Those to compare (ticked in the list): their lines instead. */
  compare: Who[]
  /** Seconds picked, or null for all. */
  range: [number, number] | null
  best: { from: number; secs: number } | null
  /** Seconds averaged per point. */
  smoothSecs: number
  /** Seconds shown (zoomed into), or null for all. */
  view: TimeView | null
  /** DPS shown (zoomed into), or null for the scale of what is in view. */
  yView: ValueView | null
}>()
const emit = defineEmits<{ range: [value: [number, number] | null]; view: [value: TimeView | null]; yView: [value: ValueView | null] }>()
const lv = useLocalView(() => props.view, (v) => emit('view', v))
const ly = useLocalView<ValueView>(() => props.yView, (v) => emit('yView', v))
const names = useNamesStore()

const PAD = { l: 48, r: 10, t: 16, b: 22 }
const canvas = useTemplateRef('canvas')

interface Line {
  name: string
  color: string
  pts: Float64Array
  dashed?: boolean
}
const lines = computed<Line[]>(() => {
  const f = props.fight
  const k = smoothPoints(props.smoothSecs, f.S)
  const line = (w: Who): Line => ({ name: w.name, color: w.color, pts: perSecond(w.dmg, f.n, f.S, k) })
  // The player in view first, then those ticked beside them.
  const own = [...(props.who ? [props.who] : []), ...props.compare.filter((w) => w.id !== props.who?.id)]
  if (own.length) {
    const avg = perSecond(f.team, f.n, f.S, k).map((x) => x / f.count)
    return f.count > 1 ? [...own.map(line), { name: t('analysis.teamAverage'), color: theme().muted, pts: avg, dashed: true }] : own.map(line)
  }
  // Everyone: the top few only; thirty lines tell nothing apart.
  return f.actors.slice(0, TEAM_LINES).map(line)
})
/** The top of the scale: the highest point shown (zoomed in, of those in view); with `all`, of the whole fight
 * (as far as the values zoom out). */
const peak = (all: boolean) => {
  const S = props.fight.S
  const [a, z] = (!all && props.view) || [0, Infinity]
  const i0 = Math.max(0, Math.floor(a / S) - 1),
    i1 = Math.min(props.fight.n, Math.ceil(z / S) + 1)
  let m = 1
  for (const l of lines.value) for (let i = i0; i < i1; i++) if (l.pts[i]! > m) m = l.pts[i]!
  return m * 1.08
}
const ymax = computed(() => peak(false))
const ytop = computed(() => peak(true))
/** Gaps to shade: each point red (the player did nothing) or gray (nobody did). */
const quiet = computed(() => {
  const f = props.fight
  const min = Math.max(1, Math.round(GAP_SECS / f.S))
  return gaps(props.who?.dmg ?? f.team, [0, f.n], min)
})

const tip = shallowRef<Tip | null>(null)
const width = ref(0)
let hover: number | null = null
/** Drag in progress: start and current x, CSS px. */
let drag: { x0: number; x1: number } | null = null

/** The axis runs to the end of the fight (its last point may cover a little past it). */
const end = () => props.fight.duration
const axis = (w = canvas.value?.clientWidth ?? 1) => timeAxis(lv.get(), end(), PAD.l, w - PAD.r)
const Tof = (x: number) => Math.min(end(), Math.max(0, axis().T(x)))
const yaxis = (h = canvas.value?.clientHeight ?? 1) => {
  const [lo, hi] = ly.get() ?? [0, ymax.value]
  return valueAxis(lo, hi, PAD.t, h - PAD.t - PAD.b)
}

const { schedule } = useCanvas(canvas, ({ w, h, begin }) => {
  const ctx = begin()
  width.value = w
  const f = props.fight
  const t = theme()
  const ax = axis(w)
  const X = ax.X
  const ph = h - PAD.t - PAD.b
  const plot = { left: PAD.l, right: w - PAD.r, top: PAD.t, height: ph }
  const ya = yaxis(h)
  const Y = ya.Y
  /** Point i at its middle; the first and last at the axis's ends, so the line spans it. */
  const xs = (i: number) => X(i === 0 ? 0 : i === f.n - 1 ? end() : (i + 0.5) * f.S)

  // What is past the plot's edges (zoomed in) is cut off.
  ctx.save()
  ctx.beginPath()
  ctx.rect(PAD.l, 0, w - PAD.l - PAD.r, h)
  ctx.clip()
  // Gaps, under everything.
  for (const [a, z] of quiet.value)
    for (let i = a; i < z; i++) {
      ctx.fillStyle = props.who && f.team[i]! > 0 ? alpha(t.bad, 0.16) : alpha(t.muted, 0.14)
      ctx.fillRect(X(i * f.S), PAD.t, X(Math.min(end(), (i + 1) * f.S)) - X(i * f.S) + 0.5, ph)
    }
  // Best stretch.
  const b = props.best
  if (b) {
    const x0 = X(b.from),
      x1 = X(b.from + b.secs)
    ctx.fillStyle = alpha(t.accent, 0.1)
    ctx.fillRect(x0, PAD.t, x1 - x0, ph)
    ctx.strokeStyle = alpha(t.accent, 0.7)
    ctx.lineWidth = 1
    ctx.strokeRect(Math.round(x0) + 0.5, PAD.t + 0.5, Math.max(1, Math.round(x1 - x0) - 1), ph - 1)
    ctx.font = t.uiFont
    ctx.fillStyle = t.accent
    ctx.textBaseline = 'bottom'
    ctx.textAlign = x0 > w - 90 ? 'right' : 'left'
    ctx.fillText(text('analysis.bestWindowChart', { n: BEST_SECS }), x0 > w - 90 ? x1 : x0, PAD.t - 2)
  }
  ctx.restore()

  drawYGrid(ctx, plot, ya.hi, 4, t, ya.lo)
  drawXLabels(ctx, ax.from, ax.to, Math.max(3, Math.floor(w / 70)), X, h - PAD.b + 6, t)

  // Lines; the first over the area it fills (one player). Zoomed into the values, what is past the plot's top or
  // bottom is cut off too.
  ctx.save()
  ctx.beginPath()
  if (ly.get()) ctx.rect(PAD.l, PAD.t, w - PAD.l - PAD.r, ph)
  else ctx.rect(PAD.l, 0, w - PAD.l - PAD.r, h)
  ctx.clip()
  const path = (pts: Float64Array) => {
    ctx.beginPath()
    for (let i = 0; i < f.n; i++) {
      if (i === 0) ctx.moveTo(xs(i), Y(pts[i]!))
      else ctx.lineTo(xs(i), Y(pts[i]!))
    }
  }
  if (props.who && !props.compare.some((w) => w.id !== props.who?.id) && lines.value[0]) {
    const l = lines.value[0]
    path(l.pts)
    ctx.lineTo(xs(f.n - 1), Math.max(PAD.t + ph, Y(0)))
    ctx.lineTo(xs(0), Math.max(PAD.t + ph, Y(0)))
    ctx.closePath()
    ctx.fillStyle = alpha(l.color, 0.15)
    ctx.fill()
  }
  ctx.lineJoin = 'round'
  for (const l of [...lines.value].reverse()) {
    path(l.pts)
    ctx.strokeStyle = l.color
    ctx.lineWidth = l.dashed ? 1.5 : 2
    ctx.setLineDash(l.dashed ? [5, 4] : [])
    ctx.stroke()
  }
  ctx.setLineDash([])
  drawBreaks(ctx, f.breaks, ax.from, ax.to, X, plot, t)

  // The span picked (or being dragged): the rest dimmed.
  const r = drag ? ([Tof(Math.min(drag.x0, drag.x1)), Tof(Math.max(drag.x0, drag.x1))] as const) : props.range
  if (r) {
    ctx.fillStyle = alpha(t.bg, 0.6)
    ctx.fillRect(PAD.l, PAD.t, X(r[0]) - PAD.l, ph)
    ctx.fillRect(X(r[1]), PAD.t, w - PAD.r - X(r[1]), ph)
    ctx.strokeStyle = t.accent
    ctx.lineWidth = 1
    for (const s of r) {
      ctx.beginPath()
      ctx.moveTo(Math.round(X(s)) + 0.5, PAD.t)
      ctx.lineTo(Math.round(X(s)) + 0.5, PAD.t + ph)
      ctx.stroke()
    }
  }
  ctx.restore()

  // Hovered point.
  const i = hover
  if (i === null || drag) {
    tip.value = null
    return
  }
  ctx.strokeStyle = t.grid
  ctx.beginPath()
  ctx.moveTo(Math.round(xs(i)) + 0.5, PAD.t)
  ctx.lineTo(Math.round(xs(i)) + 0.5, PAD.t + ph)
  ctx.stroke()
  for (const l of lines.value) {
    const y = Y(l.pts[i]!)
    if (y < PAD.t - 3 || y > PAD.t + ph + 3) continue
    ctx.fillStyle = l.color
    ctx.beginPath()
    ctx.arc(xs(i), y, 3, 0, Math.PI * 2)
    ctx.fill()
  }
  // One player: it and the average. Everyone: those doing damage, most first.
  const shown = props.who ? lines.value : lines.value.filter((l) => l.pts[i]! > 0).sort((a, b) => b.pts[i]! - a.pts[i]!)
  tip.value = {
    left: xs(i),
    time: at(i * f.S, f.S),
    rows: shown.map((l) => ({ color: l.color, name: l.name, value: compact(l.pts[i]!) })),
    casts: [],
    breaks: f.breaks.filter(([s]) => s >= i * f.S && s < (i + 1) * f.S).map(([, k]) => names.monsterName(k) || text('common.target')),
  }
})

function pointAt(x: number) {
  const f = props.fight
  if (x < PAD.l || x > (canvas.value?.clientWidth ?? 0) - PAD.r) return null
  return Math.min(f.n - 1, Math.max(0, Math.floor(Tof(x) / f.S)))
}

const plotWidth = () => Math.max(1, (canvas.value?.clientWidth ?? 0) - PAD.l - PAD.r)
useTimeGestures(canvas, {
  zoom: (k, x) => lv.set(zoomView(lv.get(), end(), k, Tof(x))),
  pan: (dx) => {
    const v = lv.get()
    if (v) lv.set(panView(v, end(), (-dx * (v[1] - v[0])) / plotWidth()))
  },
  zoomY: (k, y) => ly.set(zoomValues(ly.get() ?? [0, ymax.value], ytop.value, k, yaxis().V(y))),
  panY: (dy) => {
    const v = ly.get()
    if (v) ly.set(panValues(v, ytop.value, dy * yaxis().perPx))
  },
  yAxis: PAD.l,
  // Zoomed out first; then the span dropped.
  reset: () => {
    if (!lv.get() && !ly.get()) return emit('range', null)
    lv.set(null)
    ly.set(null)
  },
  tap: (p, touch) => {
    if (!touch) return
    const i = pointAt(p.x)
    hover = hover === i ? null : i
    schedule()
  },
  hover: (p) => {
    hover = p ? pointAt(p.x) : null
    schedule()
  },
  select: {
    move: (x0, x1) => {
      drag = { x0, x1 }
      hover = null
      schedule()
    },
    end: (x0, x1) => {
      drag = null
      const a = Tof(Math.min(x0, x1)),
        z = Tof(Math.max(x0, x1))
      if (z - a >= props.fight.S) emit('range', [a, z])
      schedule()
    },
    cancel: () => {
      drag = null
      schedule()
    },
  },
})

watch(() => [props.fight, props.who, props.compare, props.range, props.view, props.yView, props.best, lines.value, units.value, lang.value], schedule)
</script>

<template>
  <div relative min-h-0>
    <!-- Vertical swipes still scroll the page; sideways ones pick a span, two fingers zoom. -->
    <canvas ref="canvas" absolute inset-0 size-full block touch-pan-y cursor-crosshair select-none></canvas>
    <ChartTip v-if="tip" :tip="tip" :width="width" />
  </div>
</template>
