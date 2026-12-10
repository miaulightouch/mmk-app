<script setup lang="ts">
// The handle of a window being placed: drag it by this, pin it where it is.
import Icon from '@/components/Icon.vue'
import { t } from '@/lib/i18n'

defineEmits<{ pin: [] }>()
</script>

<template>
  <div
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
    <button type="button" class="btn" h-6 px-2 text-xs data-overlay-pin @click="$emit('pin')">
      <Icon name="pin" :size="12" />
      {{ t('common.pin') }}
    </button>
  </div>
</template>
