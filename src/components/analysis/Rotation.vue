<script setup lang="ts">
// When each skill was used: a lane per skill, a mark per use in the player's color, the stretches without
// damage shaded as on the DPS chart, and the span picked there left bright. Zoomed as the page's other time charts
// (two fingers or the wheel; drag sideways to move along); a tap or click on a lane names the use nearest it.
import { computed, ref, useTemplateRef, watch } from 'vue'
import { useTimeGestures, type Point } from '@/lib/chart/timeGestures'
import { panView, useLocalView, zoomView, type TimeView } from '@/lib/chart/view'
import type { Fight, RotationLane, Span } from '@/lib/analysis'
import { dur } from '@/lib/format'
import { useNamesStore } from '@/stores/names'
import { t } from '@/lib/i18n'

const props = defineProps<{ fight: Fight; lanes: RotationLane[]; color: string; gaps: Span[]; range: [number, number] | null; view: TimeView | null }>()
const emit = defineEmits<{ view: [value: TimeView | null] }>()
const lv = useLocalView(() => props.view, (v) => emit('view', v))
const names = useNamesStore()

const end = computed(() => props.fight.duration)
const win = computed(() => props.view ?? ([0, end.value] as const))
const span = computed(() => Math.max(1e-9, win.value[1] - win.value[0]))
const pct = (secs: number) => (secs * 100) / span.value + '%'
const at = (t: number) => ((Math.min(end.value, Math.max(0, t)) - win.value[0]) / span.value) * 100 + '%'
/** Each gap in runs: red where others did damage, gray where nobody did (as on the DPS chart). */
const shade = computed(() => {
  const { S, team } = props.fight
  const out: { left: string; width: string; idle: boolean }[] = []
  for (const [a, z] of props.gaps) {
    let i = a
    while (i < z) {
      const idle = !(team[i]! > 0)
      let j = i + 1
      while (j < z && !(team[j]! > 0) === idle) j++
      out.push({ left: at(i * S), width: pct((j - i) * S), idle })
      i = j
    }
  }
  return out
})
const dim = computed(() => {
  const r = props.range
  return r ? [{ left: at(0), width: pct(Math.max(0, r[0])) }, { left: at(r[1]), width: pct(end.value - Math.min(end.value, r[1])) }] : []
})
/** Labels a round number of seconds apart (as on the DPS chart), at most five. */
const scale = computed(() => {
  const [a, z] = win.value
  const every = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600].find((s) => (z - a) / s <= 4) ?? 1200
  const out = []
  for (let s = Math.ceil(a / every) * every; s <= z + 1e-9; s += every) {
    const k = (s - a) / span.value
    out.push({ left: at(s), text: dur(s), cls: k < 0.05 ? '' : k > 0.9 ? '-translate-x-full' : '-translate-x-1/2' })
  }
  return out
})
const rows = computed(() => props.lanes.map((l) => ({ ...l, slot: l.ids.map(names.skillSlot).find((x) => x) })))

// The lanes take the pointer: x from where they start.
const box = useTemplateRef<HTMLElement>('box')
/** The lanes' left and right edges and each row's top and bottom, CSS px from the box. */
function geometry() {
  const b = box.value!.getBoundingClientRect()
  const cells = [...box.value!.querySelectorAll<HTMLElement>('[data-lane]')].map((el) => el.getBoundingClientRect())
  const c = cells[0]
  return { left: (c?.left ?? b.left) - b.left, right: (c?.right ?? b.right) - b.left, rows: cells.map((r) => [r.top - b.top - 2, r.bottom - b.top + 2] as const) }
}
const secsAt = (x: number) => {
  const g = geometry()
  const [a, z] = lv.get() ?? [0, end.value]
  return a + ((x - g.left) / Math.max(1, g.right - g.left)) * (z - a)
}
/** The use named (tapped or clicked): its lane, time, and where its label goes. */
const named = ref<{ lane: number; t: number } | null>(null)
watch(() => [props.lanes, props.view], () => (named.value = null))
function nameAt(p: Point) {
  const g = geometry()
  const lane = g.rows.findIndex(([a, z]) => p.y >= a && p.y <= z)
  if (lane < 0 || p.x < g.left - 8) return (named.value = null)
  const t = secsAt(p.x)
  const times = rows.value[lane]!.times
  // Within a finger's width.
  const reach = (24 / Math.max(1, g.right - g.left)) * span.value
  let best: number | null = null
  for (const x of times) if (Math.abs(x - t) <= reach && (best === null || Math.abs(x - t) < Math.abs(best - t))) best = x
  named.value = best === null ? null : { lane, t: best }
}
const gestures = useTimeGestures(box, {
  zoom: (k, x) => lv.set(zoomView(lv.get(), end.value, k, secsAt(x))),
  pan: (dx) => {
    const g = geometry()
    const v = lv.get()
    if (v) lv.set(panView(v, end.value, (-dx * (v[1] - v[0])) / Math.max(1, g.right - g.left)))
  },
  reset: () => lv.set(null),
  tap: nameAt,
  hover: (p) => p && gestures.busy() && nameAt(p),
})
</script>

<template>
  <!-- A table: the name column is as wide as the longest name (one line, never cut); the lanes share the rest. -->
  <div ref="box" data-no-swipe px-3 pb-2 touch-pan-y select-none>
    <table w-full class="border-separate border-spacing-y-1">
      <tbody>
        <tr v-for="(l, li) in rows" :key="l.name">
          <td w-px pr-2 text-xs whitespace-nowrap><b v-if="l.slot" mr-1 font-mono :style="{ color }">{{ l.slot }}</b>{{ l.name }}<small ml-1 text-muted font-mono>{{ t('common.times', { n: l.times.length }) }}</small></td>
          <td p-0 data-lane>
            <div relative h-4 rounded-sm bg-raised overflow-hidden>
              <i v-for="(g, i) in shade" :key="'g' + i" absolute inset-y-0 :class="g.idle ? 'bg-muted opacity-15' : 'bg-bad opacity-15'" :style="{ left: g.left, width: g.width }"></i>
              <i v-for="(t, i) in l.times" :key="i" absolute inset-y-0 w-0.5 rounded-xs :style="{ left: at(t), background: color }"></i>
              <i v-for="(d, i) in dim" :key="'d' + i" absolute inset-y-0 bg-bg opacity-60 :style="d"></i>
              <i v-if="named && named.lane === li" class="-ml-0.25" absolute inset-y-0 w-1 rounded-xs bg-strong :style="{ left: at(named.t) }"></i>
            </div>
          </td>
        </tr>
        <tr>
          <td></td>
          <td p-0>
            <div relative h-4 text-xs text-muted font-mono overflow-hidden>
              <span v-for="(s, i) in scale" :key="i" absolute top-0 :class="s.cls" :style="{ left: s.left }">{{ s.text }}</span>
            </div>
          </td>
        </tr>
      </tbody>
    </table>
    <p v-if="named" text-xs text-muted>
      <b text-strong>{{ rows[named.lane]?.name }}</b>{{ t('common.space') }}<span font-mono>{{ dur(named.t) }}</span>
    </p>
  </div>
</template>
