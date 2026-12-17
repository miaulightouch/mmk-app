<script setup lang="ts">
import { computed } from 'vue'
import type { Locale } from '../combat/i18n'
import type { MiniMap, Point } from './snapshot'

const props = defineProps<{ map: MiniMap, locale: Locale }>()
const labels = computed(() => ({
  'zh-TW': ['最後觀測', '本人', '隊友', '月門'],
  ja: ['最終観測', '自分', '仲間', 'ムーンゲート'],
  en: ['Last observed', 'You', 'Party', 'Moon gate'],
})[props.locale])

// Fit the whole group with equal units on both axes. World Y points up.
const plot = computed(() => {
  const { here, party, gates } = props.map
  const points = [here, ...party, ...gates]
  const xs = points.map(p => p[0])
  const ys = points.map(p => p[1])
  const left = Math.min(...xs), right = Math.max(...xs)
  const low = Math.min(...ys), high = Math.max(...ys)
  const scale = Math.min(316 / Math.max(1, right - left), 106 / Math.max(1, high - low))
  const project = ([x, y]: Point) => ({
    cx: 168 + (x - (left + right) / 2) * scale,
    cy: 63 - (y - (low + high) / 2) * scale,
  })
  return { here: project(here), party: party.map(project), gates: gates.map(project) }
})
</script>

<template>
  <section>
    <aside>
      {{ labels[0] }}
      <span class="self">● {{ labels[1] }}</span>
      <span class="ally">● {{ labels[2] }} {{ map.party.length }}</span>
      <span class="gate">○ {{ labels[3] }} {{ map.gates.length }}</span>
    </aside>
    <svg viewBox="0 0 336 126" role="img" :aria-label="labels[0]">
      <circle v-for="(point,i) in plot.gates" :key="'g'+i" class="gate" v-bind="point" r="8" />
      <circle v-for="(point,i) in plot.party" :key="'p'+i" class="ally" v-bind="point" r="4" />
      <circle class="self" v-bind="plot.here" r="5" />
    </svg>
  </section>
</template>

<style scoped>
aside { display: flex; justify-content: space-between; font-size: 12px; line-height: 24px }
svg { display: block; width: 100%; border-radius: 6px; background: radial-gradient(#44403c 1px, transparent 1px) center / 18px 18px #141518 }
circle { stroke: #141518; stroke-width: 1.5; fill: currentColor }
.self { color: #5eead4 }
.ally { color: #93c5fd }
.gate { color: #d8b4fe; fill: none; stroke: currentColor; stroke-width: 2 }
</style>
