<script setup lang="ts">
// A game icon (an item's, a merchant's portrait) in a fixed square; a plain tile (or what the slot holds) where it has none or does not load.
import IconOrSlot from '@/components/IconOrSlot.vue'
import { iconUrl } from '@/lib/backend'
import { useNamesStore } from '@/stores/names'

defineProps<{ kind: 'item' | 'npc'; name: string; size?: number; round?: boolean; bare?: boolean }>()
const names = useNamesStore()
</script>

<template>
  <span
    inline-block
    shrink-0
    overflow-hidden
    :class="[bare ? '' : 'bg-raised border border-line', round ? 'rounded-full' : 'rounded-md']"
    :style="{ width: `${size ?? 32}px`, height: `${size ?? 32}px` }"
  >
    <IconOrSlot
      :src="names.iconsReady && name ? iconUrl(kind, name) : undefined"
      size-full
      :class="kind === 'npc' ? 'object-cover' : 'object-contain'"
    >
      <slot />
    </IconOrSlot>
  </span>
</template>
