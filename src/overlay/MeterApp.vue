<script setup lang="ts">
// The damage ranking's floating window (src-tauri/src/overlay.rs makes the window; this is its page): the fight going
// on, best first, a bar for each as long as its share of the best one's. Ours (our own character, and those marked by
// hand) are in blue. Not pinned: a handle and a pin button; pinned: only the ranking, and the mouse goes through it.
import { computed, onMounted, onUnmounted, ref, useTemplateRef } from 'vue'
import Icon from '@/components/Icon.vue'
import { api, listen } from '@/lib/backend'
import { compact, dur, rate } from '@/lib/format'
import { t } from '@/lib/i18n'
import type { MeterConfig, Ranking } from '@/types'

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
const cfg = ref<MeterConfig | null>(null)
const root = useTemplateRef('root')
const pinned = computed(() => cfg.value?.frame.pinned ?? false)
const top = computed(() => Math.max(1, ...(view.value?.rows ?? []).map((r) => r.total)))

async function frame() {
  cfg.value = (await api.getConfig()).overlay.meter
  fit()
}
function fit() {
  const el = root.value
  if (el) void api.overlayFit('meter', el.offsetWidth, el.offsetHeight)
}
function pin(v: boolean) {
  if (cfg.value) cfg.value.frame.pinned = v
  void api.overlayPin('meter', v)
}

const stops: Array<() => void> = []
let size: ResizeObserver | undefined
onMounted(async () => {
  stops.push(await listen<Ranking>('ranking', (v) => (view.value = v)))
  stops.push(await listen('overlay', () => void frame()))
  await frame()
  // The latest, if it came while this page was loading.
  for (const j of await api.overlayTake('meter')) {
    try {
      view.value = JSON.parse(j) as Ranking
    } catch {
      // Not a ranking.
    }
  }
  size = new ResizeObserver(fit)
  if (root.value) size.observe(root.value)
})
onUnmounted(() => {
  stops.forEach((s) => s())
  size?.disconnect()
})
</script>

<template>
  <div ref="root" data-meter w-65 flex flex-col gap-1 p-1 :style="{ opacity: (cfg?.opacity ?? 90) / 100 }">
    <div
      v-if="!pinned"
      data-tauri-drag-region
      data-overlay-handle
      flex
      items-center
      gap-2
      pl-2
      pr-1
      h-8
      rounded-lg
      bg-raised
      border
      border-line-strong
      cursor-move
      shadow-xl
    >
      <Icon name="grip" :size="14" text-muted pointer-events-none />
      <span flex-1 text-xs text-muted pointer-events-none>{{ t('common.dragMove') }}</span>
      <button type="button" class="btn" h-6 px-2 text-xs data-overlay-pin @click="pin(true)">
        <Icon name="pin" :size="12" />
        {{ t('common.pin') }}
      </button>
    </div>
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
  </div>
</template>
