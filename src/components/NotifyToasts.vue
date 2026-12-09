<script setup lang="ts">
// Notices popping up as they come (stores/notify.ts: those this device pops up), at the top right under the top bar,
// clear of a page's buttons at the bottom; across the bottom on a phone, where the thumb is. Each goes after a few
// seconds, or when closed; a tap on one opens the list.
import Icon from '@/components/Icon.vue'
import { t } from '@/lib/i18n'
import { useNotifyStore } from '@/stores/notify'

const notify = useNotifyStore()

/** Open the bell's list (it marks them seen). */
function openList(id: number) {
  notify.dismiss(id)
  document.querySelector<HTMLElement>('[data-notify-bell]')?.click()
}
</script>

<template>
  <div
    class="toasts max-sm:(left-2 right-2 w-auto)"
    fixed right-3 z-60 flex flex-col gap-2 w-80 pointer-events-none
    role="status"
    aria-live="polite"
  >
    <TransitionGroup name="toast">
      <div
        v-for="n in notify.toasts"
        :key="n.id"
        data-notify-toast
        flex items-start gap-2 pl-3 pr-1 py-2 rounded-lg bg-raised border border-line-strong shadow-xl text-sm pointer-events-auto
      >
        <Icon name="bell" :size="16" mt-0.5 text-accent />
        <button type="button" min-w-0 flex-1 grid gap-0.5 text-left cursor-pointer @click="openList(n.id)">
          <b font-medium text-text wrap-anywhere>{{ n.title }}</b>
          <span text-xs text-muted wrap-anywhere>{{ n.body }}</span>
        </button>
        <button type="button" class="btn-ghost" size-7 shrink-0 :aria-label="t('common.close')" :title="t('common.close')" @click="notify.dismiss(n.id)">
          <Icon name="close" :size="12" />
        </button>
      </div>
    </TransitionGroup>
  </div>
</template>

<style scoped>
/* Under the top bar; on a phone, above the status bar and its home indicator. */
.toasts {
  top: 3.25rem;
}
:root:not([data-bp~='sm']) .toasts {
  top: auto;
  bottom: calc(2.25rem + env(safe-area-inset-bottom));
}
.toast-enter-active,
.toast-leave-active {
  transition:
    opacity 0.2s,
    transform 0.2s;
}
.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  transform: translateY(0.5rem);
}
@media (prefers-reduced-motion: reduce) {
  .toast-enter-active,
  .toast-leave-active {
    transition: none;
  }
}
</style>
