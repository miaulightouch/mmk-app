// Our characters' daily and weekly missions, as the app last heard of them (sent again whole on each change).
import { defineStore } from 'pinia'
import { shallowRef, watch } from 'vue'
import { api } from '@/lib/backend'
import { type QuestCounts, movedQuest, questCounts } from '@/lib/character'
import type { Progress } from '@/types'

export const useProgressStore = defineStore('progress', () => {
  const progress = shallowRef<Progress>({ characters: [] })
  /** Asked for once; changes come as `progress` events (lib/events.ts). */
  let loaded = false

  async function load() {
    if (loaded) return
    loaded = true
    try {
      progress.value = await api.progress()
    } catch {
      loaded = false
    }
  }

  /** Each character's quest whose objectives moved last while the app listened (by name; the character page's
   * "on it now"). */
  const recentQuest = shallowRef<Record<string, number>>({})
  const counts = new Map<string, QuestCounts>()
  watch(progress, (p) => {
    let recent = recentQuest.value
    for (const c of p.characters) {
      const now = questCounts(c.records?.quests)
      const moved = movedQuest(counts.get(c.name) ?? null, now)
      counts.set(c.name, now)
      if (moved != null && recent[c.name] !== moved) recent = { ...recent, [c.name]: moved }
    }
    recentQuest.value = recent
  })

  return { progress, load, recentQuest }
})
