<script setup lang="ts">
// Page zoom (lib/zoom.ts) in the side menu: "− 100% +" across, or + over − in the icons-only column (the
// percentage small between them). Pressing the percentage returns to 100%.
import Icon from '@/components/Icon.vue'
import { t } from '@/lib/i18n'
import { useZoom } from '@/lib/zoom'

defineProps<{ stacked?: boolean; tall?: boolean }>()
const zoom = useZoom()
</script>

<template>
  <div
    role="group"
    :aria-label="t('頁面縮放')"
    flex
    items-center
    :class="stacked ? 'flex-col gap-0.5' : 'gap-1'"
    data-zoom
  >
    <button
      type="button"
      class="nav-item justify-center disabled:(opacity-40 pointer-events-none)"
      :class="[tall ? 'h-11' : stacked ? 'h-8' : 'h-10', stacked ? 'w-full order-2' : 'w-10 shrink-0']"
      :disabled="!zoom.canOut.value"
      :title="t('縮小頁面')"
      :aria-label="t('縮小頁面')"
      @click="zoom.zoomOut()"
    >
      <Icon name="minus" :size="18" />
    </button>
    <button
      type="button"
      class="nav-item justify-center tabular-nums"
      :class="stacked ? 'w-full order-3 h-5 text-xs' : 'flex-1 min-w-0 text-sm ' + (tall ? 'h-11' : 'h-10')"
      :title="t('頁面縮放 {n}%（點一下回到 100%）', { n: zoom.percent.value })"
      :aria-label="t('頁面縮放 {n}%（點一下回到 100%）', { n: zoom.percent.value })"
      @click="zoom.reset()"
    >
      {{ zoom.percent.value }}%
    </button>
    <button
      type="button"
      class="nav-item justify-center disabled:(opacity-40 pointer-events-none)"
      :class="[tall ? 'h-11' : stacked ? 'h-8' : 'h-10', stacked ? 'w-full order-1' : 'w-10 shrink-0']"
      :disabled="!zoom.canIn.value"
      :title="t('放大頁面')"
      :aria-label="t('放大頁面')"
      @click="zoom.zoomIn()"
    >
      <Icon name="plus" :size="18" />
    </button>
  </div>
</template>
