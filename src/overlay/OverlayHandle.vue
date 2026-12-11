<script setup lang="ts">
// The handle of a panel being placed: drag it by this, pin it where it is.
import { inject } from 'vue'
import Icon from '@/components/Icon.vue'
import { t } from '@/lib/i18n'
import { PANEL } from './stage'

defineEmits<{ pin: [] }>()
const panel = inject(PANEL)!
</script>

<template>
  <div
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
    touch-none
    @pointerdown.self="panel.drag"
  >
    <Icon name="grip" :size="14" text-muted pointer-events-none />
    <span flex-1 text-xs text-muted pointer-events-none>{{ t('common.dragMove') }}</span>
    <button type="button" class="btn" h-6 px-2 text-xs data-overlay-pin @pointerdown.stop @click="$emit('pin')">
      <Icon name="pin" :size="12" />
      {{ t('common.pin') }}
    </button>
  </div>
</template>
