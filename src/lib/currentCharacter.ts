// The character the character and items pages show: the one the game last told of, and what was last told of its
// records, found by its key. While its key is not told, none is shown: another character's is never shown in its
// place.
import { computed, onMounted } from 'vue'
import { progressOf } from '@/lib/character'
import { useCharacterStore } from '@/stores/character'
import { useProgressStore } from '@/stores/progress'

export function useCurrentCharacter() {
  const store = useCharacterStore()
  const progress = useProgressStore()
  onMounted(() => progress.load())
  const c = computed(() => store.now)
  /** The character as the progress store has it. */
  const told = computed(() => progressOf(c.value, progress.progress.characters))
  const records = computed(() => told.value?.records ?? null)
  return { c, told, records, progress }
}
