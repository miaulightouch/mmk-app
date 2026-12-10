<script setup lang="ts">
// The damage ranking's floating window (src-tauri/src/overlay.rs makes the window; this is its page): the fight going
// on, best first, a bar for each as long as its share of the best one's. Ours (our own character, and those marked by
// hand) are in blue. Not pinned: a handle and a pin button; pinned: only the ranking, and the mouse goes through it.
import { computed, ref, useTemplateRef } from 'vue'
import { compact, dur, rate } from '@/lib/format'
import type { Ranking } from '@/types'
import OverlayHandle from './OverlayHandle.vue'
import { useOverlay } from './useOverlay'

/** Bar colors by rank (the app's series colors, uno.config.ts). */
const BARS = [
  'bg-series-1/50',
  'bg-series-2/50',
  'bg-series-3/50',
  'bg-series-4/50',
  'bg-series-5/50',
  'bg-series-6/50',
  'bg-series-7/50',
  'bg-series-8/50',
  'bg-series-9/50',
  'bg-series-10/50',
]

const view = ref<Ranking | null>(null)
const root = useTemplateRef('root')
const { cfg, pinned, pin } = useOverlay({
  root,
  widget: 'meter',
  pick: (o) => o.meter,
  event: 'ranking',
  on: (v: Ranking) => (view.value = v),
  take: (j) => (view.value = JSON.parse(j) as Ranking),
})
const top = computed(() => Math.max(1, ...(view.value?.rows ?? []).map((r) => r.total)))
</script>

<template>
  <div ref="root" data-meter w-65 flex flex-col gap-1 p-1 :style="cfg ? { opacity: cfg.opacity / 100 } : undefined">
    <div v-if="view" class="bg-bg/90" rounded-lg border border-line px-2 py-1.5 grid gap-1 shadow-xl>
      <div flex items-baseline justify-between text-xs text-muted font-mono>
        <span>{{ dur(view.duration) }}</span>
        <span>{{ rate(view.dps) }}/s</span>
      </div>
      <div v-for="(r, i) in view.rows" :key="i" data-meter-row relative h-5 rounded overflow-hidden>
        <div
          absolute
          inset-y-0
          left-0
          rounded
          :class="r.mine ? 'bg-self/60' : BARS[i % BARS.length]"
          :style="{ width: `${(r.total / top) * 100}%` }"
        />
        <div relative h-full flex items-center justify-between gap-2 px-1.5 text-xs>
          <span min-w-0 truncate :class="r.pet ? 'text-muted' : 'text-text'">{{ r.name || '?' }}</span>
          <span shrink-0 font-mono text-strong>{{ compact(r.total) }}</span>
        </div>
      </div>
    </div>
    <!-- Below what it shows: pinning takes it away without moving what is shown (the window keeps its top). -->
    <OverlayHandle v-if="!pinned" @pin="pin(true)" />
  </div>
</template>
