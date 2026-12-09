<script setup lang="ts">
// Page zoom (lib/zoom.ts) in the side menu: "− 100% +" across (pressing the percentage returns to 100%), or, in the
// icons-only column, a magnifier that opens a slider over the steps the window takes.
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui'
import { computed } from 'vue'
import Icon from '@/components/Icon.vue'
import { t } from '@/lib/i18n'
import { useZoom, ZOOM_STEPS } from '@/lib/zoom'

defineProps<{ compact?: boolean; tall?: boolean }>()
const zoom = useZoom()

/** The slider works on the steps' positions; it ends at what the window takes. */
const at = computed({
  get: () => ZOOM_STEPS.indexOf(zoom.percent.value),
  set: (i: number) => (zoom.percent.value = ZOOM_STEPS[i] ?? zoom.percent.value),
})
const last = computed(() => ZOOM_STEPS.indexOf(zoom.max.value))
</script>

<template>
  <PopoverRoot v-if="compact">
    <PopoverTrigger
      class="nav-item justify-center"
      h-10
      :title="t('頁面縮放 {n}%', { n: zoom.percent.value })"
      :aria-label="t('頁面縮放')"
    >
      <Icon name="zoom" :size="20" />
    </PopoverTrigger>
    <PopoverPortal>
      <PopoverContent
        side="right"
        align="end"
        :side-offset="8"
        :collision-padding="8"
        class="pop"
        z-50
        p-3
        w-56
        shadow-xl
        shadow-black
      >
        <div flex items-center justify-between gap-2 mb-1>
          <span text-muted>{{ t('頁面縮放') }}</span>
          <button
            type="button"
            class="btn-ghost tabular-nums"
            px-2
            :title="t('回到 100%')"
            :aria-label="t('回到 100%')"
            @click="zoom.reset()"
          >
            {{ zoom.percent.value }}%
          </button>
        </div>
        <input
          v-model.number="at"
          type="range"
          class="seek"
          w-full
          min="0"
          :max="last"
          step="1"
          :aria-label="t('頁面縮放')"
          :aria-valuetext="`${zoom.percent.value}%`"
        />
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
  <div v-else role="group" :aria-label="t('頁面縮放')" flex items-center gap-1 data-zoom>
    <button
      type="button"
      class="nav-item justify-center disabled:(opacity-40 pointer-events-none) w-10 shrink-0"
      :class="tall ? 'h-11' : 'h-10'"
      :disabled="!zoom.canOut.value"
      :title="t('縮小頁面')"
      :aria-label="t('縮小頁面')"
      @click="zoom.zoomOut()"
    >
      <Icon name="minus" :size="18" />
    </button>
    <button
      type="button"
      class="nav-item justify-center tabular-nums flex-1 min-w-0 text-sm"
      :class="tall ? 'h-11' : 'h-10'"
      :title="t('頁面縮放 {n}%（點一下回到 100%）', { n: zoom.percent.value })"
      :aria-label="t('頁面縮放 {n}%（點一下回到 100%）', { n: zoom.percent.value })"
      @click="zoom.reset()"
    >
      {{ zoom.percent.value }}%
    </button>
    <button
      type="button"
      class="nav-item justify-center disabled:(opacity-40 pointer-events-none) w-10 shrink-0"
      :class="tall ? 'h-11' : 'h-10'"
      :disabled="!zoom.canIn.value"
      :title="t('放大頁面')"
      :aria-label="t('放大頁面')"
      @click="zoom.zoomIn()"
    >
      <Icon name="plus" :size="18" />
    </button>
  </div>
</template>
