// Guild channel lines heard while the app runs, for the page to append to what it shows (`guild-chat` events,
// lib/events.ts). The log itself is asked for by the page.
import { defineStore } from 'pinia'
import { ref } from 'vue'
import type { ChatHeard, ChatLine } from '@/types'

/** The game service and guild a line was said in, as one key. */
export const chatKey = (region: string, guild: string) => `${region}/${guild}`

export const useChatStore = defineStore('chat', () => {
  /** The lines heard since the app started, by `chatKey`, newest last; the page keeps its own copy and joins by number. */
  const heard = ref<Record<string, ChatLine[]>>({})
  /** Counts the batches heard, for a page to notice one. */
  const tick = ref(0)
  /** The last batch's guild: a page that does not list it yet asks for the guilds again. */
  const last = ref<{ region: string; guild: string; name: string } | null>(null)
  function hear(h: ChatHeard) {
    const k = chatKey(h.region, h.guild)
    heard.value[k] = [...(heard.value[k] ?? []), ...h.lines].slice(-500)
    last.value = { region: h.region, guild: h.guild, name: h.name }
    tick.value++
  }
  /** Counts the times lines may have been missed (a viewer's connection came back): a page asks for the log again. */
  const missed = ref(0)
  return { heard, tick, last, hear, missed }
})
