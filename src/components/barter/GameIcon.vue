<script setup lang="ts">
// A game icon (an item's, a merchant's portrait) in a fixed square; a plain tile (or what the slot holds) where it has none or does not load.
import { ref, watch } from 'vue'
import { iconUrl } from '@/lib/backend'

const props = defineProps<{ kind: 'item' | 'npc'; name: string; size?: number; round?: boolean; bare?: boolean }>()
const failed = ref(false)
watch(
  () => props.name,
  () => (failed.value = false),
)
</script>

<template>
  <span
    inline-block
    shrink-0
    overflow-hidden
    :class="[bare ? '' : 'bg-raised border border-line', round ? 'rounded-full' : 'rounded-md']"
    :style="{ width: `${size ?? 32}px`, height: `${size ?? 32}px` }"
  >
    <img
      v-if="name && !failed"
      :src="iconUrl(kind, name)"
      alt=""
      size-full
      :class="kind === 'npc' ? 'object-cover' : 'object-contain'"
      @error="failed = true"
    />
    <slot v-else />
  </span>
</template>
