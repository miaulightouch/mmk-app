<script setup lang="ts">
// A line behind a summary card's value: our side's (or our own character's) DPS or critical hit rate over time, over the
// seconds the DPS chart shows (stores/chartView.ts, whether or not the chart is on screen) and with its smoothing.
// Redrawn once per animation frame at most.
import { computed, onBeforeUnmount, onMounted, useTemplateRef, watch } from 'vue'
import { useCanvas } from '@/lib/chart/canvas'
import { critRate, smooth, smoothPoints } from '@/lib/series'
import { alpha, theme } from '@/lib/theme'
import { useChartViewStore } from '@/stores/chartView'
import { useMeterStore } from '@/stores/meter'
import { usePrefsStore } from '@/stores/prefs'

const props = defineProps<{ kind: 'dps' | 'crit' }>()
const meter = useMeterStore()
const prefs = usePrefsStore()
const cv = useChartViewStore()
const canvas = useTemplateRef('canvas')

/** Values per point, and the top of the vertical scale. */
const series = computed(() => {
  const v = meter.view
  const src = prefs.personal ? meter.me : v
  if (!v || !src || !src.timeline.length) return null
  const s = v.step || 1
  const k = smoothPoints(prefs.smoothSecs, s)
  if (props.kind === 'crit') return { s, pts: critRate(src.hitTimeline ?? [], k), max: 1 }
  const pts = smooth(src.timeline, k, 1 / s)
  let max = 1
  for (const p of pts) if (p > max) max = p
  return { s, pts, max: max * 1.08 }
})

const { schedule } = useCanvas(canvas, ({ w, h, begin }) => {
  const ctx = begin()
  const d = series.value
  const win = cv.win
  if (!d || !win || win.to <= win.from) return
  const { s, pts, max } = d
  const X = (t: number) => ((t - win.from) / (win.to - win.from)) * w
  const Y = (y: number) => h - 2 - (y / max) * (h - 4)
  const a = Math.max(0, Math.floor(win.from / s) - 1)
  // Live: finished points only, and 0 damage where nothing landed yet.
  const b = Math.min(win.full ?? pts.length, Math.ceil(win.to / s) + 1)
  const t = theme()
  ctx.strokeStyle = alpha(props.kind === 'crit' ? t.accent : t.self, 0.4)
  ctx.lineWidth = 1.5
  ctx.lineJoin = 'round'
  ctx.beginPath()
  let pen = false
  for (let i = a; i < b; i++) {
    const y = i < pts.length ? pts[i]! : props.kind === 'crit' ? NaN : 0
    // Seconds without hits have no rate: the line runs straight on to the next one.
    if (Number.isNaN(y)) continue
    const x = X((i + 0.5) * s)
    if (pen) ctx.lineTo(x, Y(y))
    else ctx.moveTo(x, Y(y))
    pen = true
  }
  ctx.stroke()
})

watch([series, () => cv.win], schedule)
let release = () => {}
onMounted(() => (release = cv.use()))
onBeforeUnmount(() => release())
</script>

<template>
  <canvas ref="canvas" absolute inset-0 size-full pointer-events-none></canvas>
</template>
