// Which of our characters a page shows (progress, quests, barter, altering): the one picked by its key, or the one
// told of last while none is picked (or the picked one is no longer kept). Shared by those pages with
// <CharacterPicker>, so a pick is made and found one way only.
import { computed, ref, type Ref } from 'vue'
import type { CharacterProgress } from '@/types'

/** The character of `id` among `chars`, else the first (the one told of last: the list is newest first). */
export function pickedOf<T extends Pick<CharacterProgress, 'id'>>(
  chars: readonly T[],
  id: string | null,
): T | undefined {
  return (id != null ? chars.find((c) => c.id === id) : undefined) ?? chars[0]
}

/** The picked character's key (`pick`, set by <CharacterPicker>) and the character it finds (`char`). */
export function usePickedCharacter<T extends Pick<CharacterProgress, 'id'>>(chars: Ref<readonly T[]>) {
  const pick = ref<string | null>(null)
  const char = computed(() => pickedOf(chars.value, pick.value))
  return { pick, char }
}
