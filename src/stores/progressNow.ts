// How our characters' progress stands now, as the app works it out by the game's rules (src-tauri/src/rules.rs):
// missions open and left, what is left in the shops, quests and jobs with their texts as the game shows them. Asked
// for again whenever the progress or the game's names change, and every half minute while a page uses it (resets and
// deadlines pass with time).
import { useIntervalFn } from '@vueuse/core'
import { defineStore } from 'pinia'
import { onMounted, shallowRef, watch } from 'vue'
import { api } from '@/lib/backend'
import { report } from '@/lib/report'
import { useNamesStore } from '@/stores/names'
import { useProgressStore } from '@/stores/progress'
import type { CharacterNow, ProgressNow } from '@/types'

export const useProgressNowStore = defineStore('progressNow', () => {
  const now = shallowRef<ProgressNow | null>(null)
  let asked = 0

  async function refresh() {
    // Only the answer to the latest ask is kept: an older one may land after it.
    const n = ++asked
    try {
      const v = await api.progressNow()
      if (n === asked) now.value = v
    } catch (e) {
      report('progressNow')(e)
    }
  }

  /** `id`'s (`CharacterProgress.id`), once worked out. */
  function of(id: string | undefined): CharacterNow | null {
    return (id && now.value?.characters.find((c) => c.id === id)) || null
  }

  return { now, refresh, of }
})

/** The store, kept up to date while the calling component is mounted. */
export function useProgressNow() {
  const store = useProgressNowStore()
  const progress = useProgressStore()
  const names = useNamesStore()
  // The game's names as read, not the places seen (asked for every few seconds on the quests page).
  watch(
    () => [progress.progress, names.loads],
    () => void store.refresh(),
  )
  useIntervalFn(() => void store.refresh(), 30_000)
  onMounted(() => void store.refresh())
  return store
}
