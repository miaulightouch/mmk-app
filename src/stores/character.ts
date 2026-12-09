// Our character now, for the character page (`character` events, lib/events.ts; asked for once at start).
import { defineStore } from 'pinia'
import { ref } from 'vue'
import type { Character } from '@/types'

export const useCharacterStore = defineStore('character', () => {
  /** Null until the app is asked. */
  const now = ref<Character | null>(null)
  return { now }
})
