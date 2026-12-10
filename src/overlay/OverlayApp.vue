<script setup lang="ts">
// The notices' floating window (src-tauri/src/overlay.rs makes the window; this is its page). Not pinned: a handle to
// drag it by, a button to pin it, and a sample where the notices will show. Pinned: only the notices, and the mouse
// goes through them to the game. Each goes after the seconds the settings say, then a pinned window with none closes.
import { onUnmounted, ref, useTemplateRef, watch } from 'vue'
import Icon from '@/components/Icon.vue'
import { api } from '@/lib/backend'
import { t } from '@/lib/i18n'
import type { Notification } from '@/types'
import OverlayHandle from './OverlayHandle.vue'
import { useOverlay } from './useOverlay'

/** How many show at once. */
const MAX = 5
/** What a pinned window waits with nothing to show before it closes (ms): a notice may come right after another. */
const IDLE_MS = 800

type Shown = Notification & { key: number }
const toasts = ref<Shown[]>([])
const root = useTemplateRef('root')
let seq = 0
let idle = 0

const { cfg, pinned, pin, loaded } = useOverlay({
  root,
  widget: 'notice',
  pick: (o) => ({ frame: o.notice, secs: o.noticeSecs }),
  event: 'notify',
  on: (n: Notification | null) => n && pop(n),
  take: (j) => pop(JSON.parse(j) as Notification),
})

function pop(n: Notification) {
  const s: Shown = { ...n, key: ++seq }
  toasts.value = [...toasts.value, s].slice(-MAX)
  // The seconds are the settings' (a notice that came before they were read waits for them).
  void loaded.then(() => {
    const secs = cfg.value?.secs ?? 0
    if (secs > 0) setTimeout(() => dismiss(s.key), secs * 1000)
  })
}
function dismiss(key: number) {
  toasts.value = toasts.value.filter((x) => x.key !== key)
}

watch(
  [pinned, () => toasts.value.length],
  ([p, n]) => {
    clearTimeout(idle)
    if (p && !n) idle = window.setTimeout(() => void api.overlayIdle(), IDLE_MS)
  },
  { flush: 'post' },
)
onUnmounted(() => clearTimeout(idle))
</script>

<template>
  <div ref="root" data-overlay w-85 flex flex-col gap-2 p-1>
    <div
      v-for="n in toasts"
      :key="n.key"
      data-overlay-toast
      flex
      items-start
      gap-2
      pl-3
      pr-1
      py-2
      rounded-lg
      bg-raised
      border
      border-line-strong
      shadow-xl
      text-sm
    >
      <Icon name="bell" :size="16" mt-0.5 text-accent />
      <div min-w-0 flex-1 grid gap-0.5>
        <b font-medium text-text wrap-anywhere>{{ n.title }}</b>
        <span text-xs text-muted wrap-anywhere>{{ n.body }}</span>
      </div>
      <button
        v-if="!pinned"
        type="button"
        class="btn-ghost"
        size-7
        shrink-0
        :aria-label="t('common.close')"
        :title="t('common.close')"
        @click="dismiss(n.key)"
      >
        <Icon name="close" :size="12" />
      </button>
    </div>
    <p
      v-if="!pinned && !toasts.length"
      data-overlay-sample
      px-3
      py-2
      rounded-lg
      bg-raised
      border
      border-line
      text-xs
      text-muted
    >
      {{ t('common.noticesShowHere') }}
    </p>
    <!-- Below what it shows: pinning takes it away without moving what is shown (the window keeps its top). -->
    <OverlayHandle v-if="!pinned" @pin="pin(true)" />
  </div>
</template>
