// Our characters' daily and weekly missions, as the app last heard of them (sent again whole on each change).
import { defineStore } from 'pinia'
import { shallowRef } from 'vue'
import { api } from '@/lib/backend'
import type { Progress } from '@/types'
import { report } from '@/lib/report'

export const useProgressStore = defineStore('progress', () => {
  const progress = shallowRef<Progress>({ characters: [] })
  /** Asked for once; changes come as `progress` events (lib/events.ts). */
  let loaded = false

  async function load() {
    if (loaded) return
    loaded = true
    try {
      progress.value = await api.progress()
    } catch (e) {
      report('progress')(e)
      loaded = false
    }
  }

  return { progress, load }
})
