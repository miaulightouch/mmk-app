// Guild channel lines heard while the app runs, for the page to append to what it shows (`guild-chat` events,
// lib/events.ts). The log itself is asked for by the page.
import { defineStore } from 'pinia'
import { ref } from 'vue'
import type { ChatLine } from '@/types'

export const useChatStore = defineStore('chat', () => {
  /** The lines heard since the app started, newest last; the page keeps its own copy and joins by number. */
  const heard = ref<ChatLine[]>([])
  /** Counts the batches heard, for a page to notice one. */
  const tick = ref(0)
  function hear(lines: ChatLine[]) {
    heard.value = [...heard.value, ...lines].slice(-500)
    tick.value++
  }
  return { heard, tick, hear }
})
