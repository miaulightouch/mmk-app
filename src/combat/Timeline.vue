<script setup lang="ts">
import { onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import type { Curve } from './trends'
import type { Page, TimeRange } from './client'
import { clock, formatSummary, strings, type Locale } from './i18n'

defineOptions({ name: 'CombatTimeline' })

const props = defineProps<{
  first: bigint
  head: bigint
  trend: Page['trend']
  curves?: Curve[]
  highlight?: string | null
  fit?: boolean
  casts: boolean
  personal?: boolean
  selection?: TimeRange | null
  locale: Locale
}>()
const emit = defineEmits<{ select: [range: TimeRange | null], latest: [] }>()
const root = ref<HTMLElement>()
const gutter = props.curves ? 56 : 40
const initialScale = 100_000_000 // ns per CSS pixel
let scale = initialScale
let autoFit = props.fit
let width = 1
let height = 1
let fixed: bigint | null = null
let frame = 0
let observer: ResizeObserver | undefined
const pointers = new Map<number, { x: number, y: number }>()
let drag: { x: number, time: bigint, pan: boolean } | null = null
let pinch: { time: bigint, distance: number, scale: number } | null = null
let preview: [bigint, bigint] | null = null

function offset(px: number) {
  return BigInt(Math.round(px * scale))
}

function viewport() {
  const span = offset(width)
  const end = props.head - span
  const start = fixed ?? end
  const left = start < props.first || end < props.first ? props.first : start > end ? end : start
  return { left, right: left + span > props.head ? props.head : left + span }
}

function project() {
  const { left, right } = viewport()
  const x = (time: bigint) => gutter + Number(time - left) / scale
  const values = props.trend.map(p => props.personal ? p.localCasts : props.casts ? p.casts : p.events)
  const series = props.curves?.map(curve => {
    const points = curve.points.filter(p => p.stop > left && p.time <= right)
    return { ...curve, points }
  })
  let peak = Math.max(1, ...values.map(v => v ?? 0))
  for (const line of series ?? []) for (const point of line.points) peak = Math.max(peak, point.value)
  const levels = []
  const stepY = Math.max(1, Math.ceil(peak / (height < 110 ? 2 : 4)))
  for (let level = 0; level <= peak - stepY; level += stepY) levels.push(level)
  levels.push(peak)
  const y = (v: number) => 8 + (height - 32) * (1 - v / peak)
  // Each point summarizes a half-open interval. Intersect the entire bin
  // with the viewport, even when its left edge is off screen.
  const [first, second] = props.trend
  const binWidth = first && second ? BigInt(second.tsNs) - BigInt(first.tsNs) : 1n
  const end = props.selection ? BigInt(props.selection.endNs) : props.head + 1n
  const points = props.trend.flatMap((p, i) => {
    const value = values[i]
    const start = BigInt(p.tsNs)
    const stop = start + binWidth < end ? start + binWidth : end
    if (value == null || start > right || stop <= left) return []
    const from = start < left ? left : start
    const to = stop > right ? right : stop
    return [{ x: x(from), x2: x(to), y: y(value), value, start, stop }]
  })
  const labels = []
  const minSeconds = Math.max(1, 76 * scale / 1e9)
  const unit = 10 ** Math.floor(Math.log10(minSeconds))
  const step = BigInt(([1, 2, 5, 10].find(n => n * unit >= minSeconds) ?? 10) * unit) * 1000000000n
  for (let time = props.first + (left - props.first) / step * step; time <= right; time += step) {
    if (time >= left && x(time) < x(right) - 68) {
      labels.push({ x: x(time), text: clock(time - props.first) })
    }
  }
  labels.push({ x: Math.max(gutter, Math.min(width + gutter - 21, x(right))), text: clock(right - props.first) })
  const range = preview ?? (props.selection ? [BigInt(props.selection.startNs), BigInt(props.selection.endNs)] : null)
  const mark = range && { x: x(range[0]), width: x(range[1]) - x(range[0]) }
  return {
    left, right, points, labels, mark, height, width, following: fixed === null,
    lines: series?.map(line => {
      const values = line.points.map(p => x(p.time) + ',' + y(p.value))
      const last = line.points.at(-1)
      if (last) values.push(x(last.stop) + ',' + y(last.value))
      return { id: line.id, color: line.color, coordinates: values.join(' ') }
    }),
    levels: levels.map(value => ({ value, y: y(value) })),
  }
}

const plot = shallowRef(project())
function schedule() {
  if (frame) return
  frame = requestAnimationFrame(() => {
    frame = 0
    if (!root.value) return
    const rect = root.value.getBoundingClientRect()
    width = Math.max(1, rect.width - gutter)
    height = Math.max(40, rect.height)
    if (autoFit) scale = Math.max(1, Math.ceil(Number(props.head - props.first) / width))
    plot.value = project()
  })
}

onMounted(() => {
  if (typeof ResizeObserver !== 'undefined') {
    observer = new ResizeObserver(schedule)
    observer.observe(root.value!)
  }
  schedule()
})
onUnmounted(() => {
  observer?.disconnect()
  cancelAnimationFrame(frame)
})
watch(() => [props.first, props.head, props.selection, props.trend, props.curves, props.casts, props.personal], schedule)

function latest() {
  fixed = null
  emit('latest')
  schedule()
}
function move(left: bigint) {
  fixed = left + offset(width) >= props.head ? null : left < props.first ? props.first : left
  schedule()
}
function zoom(anchor: bigint, center: number, next: number) {
  autoFit = false
  const full = Number(props.head - props.first) / width
  scale = Math.max(1, Math.min(Math.max(initialScale, full), Math.round(next)))
  move(anchor - offset(center))
}
function pointerX(e: MouseEvent) {
  return Math.max(0, Math.min(width, e.clientX - root.value!.getBoundingClientRect().left - gutter))
}
function timeAt(px: number) {
  const t = viewport().left + offset(px)
  return t < props.head ? t : props.head
}
function wheel(e: WheelEvent) {
  const center = pointerX(e)
  zoom(timeAt(center), center, scale * Math.exp(e.deltaY * 0.002))
}
function gesture() {
  const [a, b] = pointers.values()
  if (!a || !b) return
  return {
    center: (a.x + b.x) / 2,
    distance: Math.max(1, Math.hypot(a.x - b.x, a.y - b.y)),
  }
}
function down(e: PointerEvent) {
  if (e.button > 0 || pointers.size >= 2) return
  root.value?.setPointerCapture?.(e.pointerId)
  const px = pointerX(e)
  pointers.set(e.pointerId, { x: px, y: e.clientY })
  if (pointers.size === 1) {
    drag = { x: px, time: timeAt(px), pan: e.shiftKey }
  } else {
    drag = null
    preview = null
    const { center, distance } = gesture()!
    pinch = { time: timeAt(center), distance, scale }
    schedule()
  }
}
function motion(e: PointerEvent) {
  if (!pointers.has(e.pointerId)) return
  const px = pointerX(e)
  pointers.set(e.pointerId, { x: px, y: e.clientY })
  if (pinch) {
    const { center, distance } = gesture()!
    zoom(pinch.time, center, pinch.scale * pinch.distance / distance)
  } else if (drag?.pan) {
    move(drag.time - offset(px))
  } else if (drag) {
    const t = timeAt(px)
    preview = t < drag.time ? [t, drag.time] : [drag.time, t]
    schedule()
  }
}
function release(e: PointerEvent) {
  if (!pointers.has(e.pointerId)) return
  if (e.type === 'pointerup' && drag && !drag.pan && Math.abs(pointerX(e) - drag.x) >= 3) {
    motion(e)
    if (preview && preview[1] > preview[0]) {
      const [start, end] = preview
      const throughLast = !props.curves && end === props.head
      emit('select', { startNs: String(start), endNs: String(throughLast ? end + 1n : end) })
    }
  }
  pointers.delete(e.pointerId)
  drag = null
  pinch = null
  preview = null
  schedule()
}
function key(e: KeyboardEvent) {
  switch (e.key) {
    case 'End': latest(); break
    case 'ArrowLeft': move(viewport().left - offset(width / 4)); break
    case 'ArrowRight': move(viewport().left + offset(width / 4)); break
    case '+': case '=': zoom(timeAt(width / 2), width / 2, scale / 1.25); break
    case '-': zoom(timeAt(width / 2), width / 2, scale * 1.25); break
    case '0': autoFit = props.fit; scale = initialScale; fixed = null; schedule(); break
    case 'Escape': emit('select', null); break
    default: return
  }
  e.preventDefault()
}
defineExpose({ latest, plot })
</script>

<template>
  <div ref="root" role="region" tabindex="0" class="plot" :aria-label="strings[locale].chart"
       :data-left="String(plot.left)" :data-right="String(plot.right)"
       @wheel.prevent="wheel" @pointerdown="down" @pointermove="motion"
       @pointerup="release" @pointercancel="release" @lostpointercapture="release" @keydown="key">
    <svg width="100%" height="100%" aria-hidden="true">
      <g v-for="level in plot.levels" :key="level.value">
        <line :x1="gutter" x2="100%" :y1="level.y" :y2="level.y" stroke="currentColor" stroke-dasharray="3 4" opacity=".3"/>
        <text :x="gutter - 6" :y="level.y + 4" text-anchor="end">{{ curves ? formatSummary(level.value, true, locale) : level.value }}</text>
      </g>
      <text v-for="label in plot.labels" :key="label.x" :x="label.x" :y="plot.height - 4"
            text-anchor="middle">{{ label.text }}</text>
      <svg :x="gutter" :width="plot.width" height="100%" overflow="hidden">
        <g :transform="'translate(-' + gutter + ' 0)'">
          <rect v-if="plot.mark" v-bind="plot.mark" y="6" :height="plot.height - 28"
                class="fill-yellow-400" opacity=".18"/>
          <polyline v-for="line in plot.lines" :key="line.id" data-testid="dps-line" :data-instance="line.id"
                    :points="line.coordinates" :stroke="line.color" :stroke-width="highlight === line.id ? 3 : 2"
                    :opacity="!highlight || highlight === line.id ? 1 : .3" fill="none" stroke-linejoin="round"/>
          <polyline v-if="!personal && !curves" :points="plot.points.map(p => p.x + ',' + p.y).join(' ')"
                    class="stroke-yellow-400" stroke-width="2" fill="none"/>
          <g v-for="(p, i) in plot.points" :key="String(p.start)">
            <title>{{ clock(p.start - first) }} – {{ clock(p.stop - first) }} · {{ p.value }}</title>
            <line v-if="personal || i === plot.points.length - 1" :x1="p.x" :x2="p.x2" :y1="p.y" :y2="p.y"
                  class="stroke-yellow-400" stroke-width="2"/>
            <circle v-if="personal || plot.points.length === 1" :cx="(p.x + p.x2) / 2" :cy="p.y" r="2.4" class="fill-yellow-400"/>
          </g>
        </g>
      </svg>
    </svg>
  </div>
</template>

<style scoped>
.plot { position: relative; flex: 1; min-height: 132px; touch-action: none; user-select: none; cursor: crosshair }
.plot > svg { position: absolute; inset: 0; color: var(--colors-stone-400) }
text { fill: currentColor; font-size: 11px }
</style>
