<script setup lang="ts">
// The buttons that pick which of our characters a page shows (progress, quests, barter, altering). A character is
// picked by its key (`CharacterProgress.id`), never by its name: two characters may share a name, and one renamed
// stays the same character. Anything else the page puts in the row goes in the default slot, after the buttons.
import type { CharacterProgress } from '@/types'

defineProps<{ chars: readonly Pick<CharacterProgress, 'id' | 'name'>[]; picked: string }>()
const emit = defineEmits<{ pick: [id: string] }>()
</script>

<template>
  <div flex flex-wrap items-center gap-1.5 data-character-picker>
    <button
      v-for="c in chars"
      :key="c.id"
      class="btn"
      :class="c.id === picked ? 'border-accent text-accent' : ''"
      :aria-pressed="c.id === picked"
      :data-character="c.id"
      @click="emit('pick', c.id)"
    >
      {{ c.name }}
    </button>
    <slot />
  </div>
</template>
