// The character the character and items pages show: the one the game last told of, and what was last told of its
// records (by its name; the newest character's while it is not known).
import { computed, onMounted } from 'vue'
import { useCharacterStore } from '@/stores/character'
import { useProgressStore } from '@/stores/progress'

export function useCurrentCharacter() {
  const store = useCharacterStore()
  const progress = useProgressStore()
  onMounted(() => progress.load())
  const c = computed(() => store.now)
  /** The character as the progress store has it (its name's, else the newest). */
  const told = computed(() => {
    const all = progress.progress.characters
    return c.value?.name != null ? all.find((x) => x.name === c.value!.name) : all[0]
  })
  const records = computed(() => told.value?.records ?? null)
  return { c, told, records, progress }
}
