<script setup lang="ts">
// The notices' floating window (src-tauri/src/overlay.rs makes the window; this is its page). Not pinned: a handle to
// drag it by, a button to pin it, and a sample where the notices will show. Pinned: only the notices, and the mouse
// goes through them to the game. Each goes after the seconds the settings say, then a pinned window with none closes.
import { onMounted, onUnmounted, ref, useTemplateRef, watch } from 'vue'
import Icon from '@/components/Icon.vue'
import { api, listen } from '@/lib/backend'
import { t } from '@/lib/i18n'
import type { Notification } from '@/types'

/** How many show at once. */
const MAX = 5
/** What a pinned window waits with nothing to show before it closes (ms): a notice may come right after another. */
const IDLE_MS = 800

type Shown = Notification & { key: number }
const toasts = ref<Shown[]>([])
const pinned = ref(false)
const secs = ref(8)
const root = useTemplateRef('root')
let seq = 0
let idle = 0

function pop(n: Notification) {
  const s: Shown = { ...n, key: ++seq }
  toasts.value = [...toasts.value, s].slice(-MAX)
  if (secs.value > 0) setTimeout(() => dismiss(s.key), secs.value * 1000)
}
function dismiss(key: number) {
  toasts.value = toasts.value.filter((x) => x.key !== key)
}

async function frame() {
  const c = (await api.getConfig()).overlay
  pinned.value = c.notice.pinned
  secs.value = c.noticeSecs
  fit()
}
function fit() {
  const el = root.value
  if (el) void api.overlayFit('notice', el.offsetWidth, el.offsetHeight)
}
function pin(v: boolean) {
  pinned.value = v
  void api.overlayPin('notice', v)
}

watch(
  [pinned, () => toasts.value.length],
  ([p, n]) => {
    clearTimeout(idle)
    if (p && !n) idle = window.setTimeout(() => void api.overlayIdle(), IDLE_MS)
  },
  { flush: 'post' },
)

const stops: Array<() => void> = []
let size: ResizeObserver | undefined
onMounted(async () => {
  stops.push(await listen<Notification | null>('notify', (n) => n && pop(n)))
  stops.push(await listen('overlay', () => void frame()))
  await frame()
  // What came while this page was loading.
  for (const j of await api.overlayTake('notice')) {
    try {
      pop(JSON.parse(j) as Notification)
    } catch {
      // Not a notice.
    }
  }
  size = new ResizeObserver(fit)
  if (root.value) size.observe(root.value)
})
onUnmounted(() => {
  stops.forEach((s) => s())
  size?.disconnect()
  clearTimeout(idle)
})
</script>

<template>
  <div ref="root" data-overlay w-85 flex flex-col gap-2 p-1>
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
  </div>
</template>
