<script setup lang="ts">
// The altering (加工) window over the game (src-tauri/src/overlay.rs makes the window; this is its page): each facility
// that is making something, with how long it has left in all and how far the work being made is. As the progress page
// shows it (lib/altering.ts); the progress comes as `progress` events, counted each second on this device's clock. Not
// pinned: a handle and a pin button; pinned: only the facilities, and the mouse goes through them.
import { useIntervalFn } from '@vueuse/core'
import { computed, onMounted, ref, useTemplateRef } from 'vue'
import IconOrSlot from '@/components/IconOrSlot.vue'
import { clock, facilities, facilityIconName, facilityName, percent } from '@/lib/altering'
import { iconUrl } from '@/lib/backend'
import { t } from '@/lib/i18n'
import { useNamesStore } from '@/stores/names'
import { useProgressStore } from '@/stores/progress'
import type { Progress } from '@/types'
import OverlayHandle from './OverlayHandle.vue'
import { useOverlay } from './useOverlay'

const root = useTemplateRef('root')
const store = useProgressStore()
const names = useNamesStore()
const now = ref(Date.now() / 1000)
useIntervalFn(() => (now.value = Date.now() / 1000), 1000)

const { pinned, pin } = useOverlay({
  root,
  widget: 'altering',
  pick: (o) => o.altering,
  event: 'progress',
  on: (p: Progress) => (store.progress = p),
  take: (j) => (store.progress = JSON.parse(j) as Progress),
})
onMounted(() => {
  void store.load()
  void names.load()
})

/** The first character that has been told its facilities (the progress page's first choice too). */
const altering = computed(() => store.progress.characters.find((c) => c.records?.altering)?.records?.altering ?? null)
const busy = computed(() => (altering.value ? facilities(altering.value, names.names, now.value).busy : []))
const icon = (f: (typeof busy.value)[number]['facility']) => {
  const n = facilityIconName(names.names, f)
  return names.iconsReady && n ? iconUrl('facility', n) : ''
}
</script>

<template>
  <div ref="root" data-altering w-70 flex flex-col gap-1 p-1>
    <p
      v-if="!pinned && !busy.length"
      data-altering-empty
      px-3
      py-2
      rounded-lg
      bg-raised
      border
      border-line
      text-xs
      text-muted
    >
      {{ t('altering.empty') }}
    </p>
    <div
      v-for="f in busy"
      :key="f.facility"
      data-altering-facility
      rounded-lg
      border
      border-line
      bg-bg
      px-2
      py-1.5
      grid
      gap-1
      shadow-xl
    >
      <div flex items-center gap-1.5 text-xs>
        <IconOrSlot :src="icon(f.facility)" size-5 shrink-0 object-contain />
        <b min-w-0 flex-1 font-medium text-text wrap-anywhere>{{ facilityName(names.names, f.facility) }}</b>
        <span shrink-0 tabular-nums :class="f.left ? 'text-accent' : 'text-good'" data-total>{{
          f.left ? t('altering.allDoneIn', { time: clock(f.left) }) : t('altering.allDone')
        }}</span>
        <span shrink-0 tabular-nums text-muted>{{ f.done }}/{{ f.works.length }}</span>
      </div>
      <template v-for="w in f.works.filter((x) => x.making).slice(0, 1)" :key="w.start">
        <div flex items-baseline justify-between gap-2 text-xs data-making>
          <span min-w-0 text-muted wrap-anywhere>{{ w.name }}</span>
          <span shrink-0 tabular-nums text-muted>{{ percent(w) }}%</span>
        </div>
        <div h-1 rounded bg-raised overflow-hidden>
          <div h-full bg-accent :style="{ width: `${w.progress * 100}%` }" />
        </div>
      </template>
    </div>
    <!-- Below what it shows: pinning takes it away without moving what is shown (the window keeps its top). -->
    <OverlayHandle v-if="!pinned" @pin="pin(true)" />
  </div>
</template>
