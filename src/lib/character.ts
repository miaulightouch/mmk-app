// What the character page shows of our character (views/CharacterPage.vue): its gear in two columns as the game lays
// it out around the character, and how much it carries.
import { N, t, type Key } from '@/lib/i18n'
import type {
  Character,
  CharacterProgress,
  EquipSlot,
  Gear,
  InventoryState,
  ItemLabel,
  Load,
  Rarity,
} from '@/types'

/** Whether the kept character `kept` is `c` (the one the game tells of now): by its key, never its name; not while
 * `c`'s key is not told. */
export function isCharacter(
  c: Pick<Character, 'id'> | null | undefined,
  kept: Pick<CharacterProgress, 'id'> | null | undefined,
) {
  return c?.id != null && kept?.id === c.id
}

/** `c`'s entry among the characters kept, by its key: none while its key is not told (never another's). */
export function progressOf(c: Character | null | undefined, all: CharacterProgress[]) {
  return all.find((x) => isCharacter(c, x))
}

/** The gear's two columns, top to bottom. */
export const LEFT: EquipSlot[] = ['weapon', 'head', 'top', 'bottom', 'gloves']
export const RIGHT: EquipSlot[] = ['shoes', 'necklace', 'ring1', 'ring2', 'emblem']

export const SLOT_NAMES: Record<EquipSlot, Key> = {
  weapon: N('character.weapon'),
  head: N('character.head'),
  top: N('character.top'),
  bottom: N('character.bottom'),
  gloves: N('character.gloves'),
  shoes: N('character.shoes'),
  necklace: N('character.necklace'),
  ring1: N('character.ring1'),
  ring2: N('character.ring2'),
  emblem: N('character.emblem'),
  other: N('common.other'),
}

/** A column's slots, each with what is worn there (null: nothing, or not known yet). */
export function column(c: Character | null, slots: EquipSlot[]): { slot: EquipSlot; gear: Gear | null }[] {
  return slots.map((slot) => ({ slot, gear: c?.equipment.find((g) => g.slot === slot) ?? null }))
}

/** Gear worn in a slot neither column has (none is known today): shown after them. */
export function others(c: Character | null): Gear[] {
  const shown = new Set<EquipSlot>([...LEFT, ...RIGHT])
  return c?.equipment.filter((g) => !shown.has(g.slot)) ?? []
}

const num = (x: number, digits: number) =>
  x.toLocaleString(undefined, { minimumFractionDigits: 0, maximumFractionDigits: digits })

/** "869.7 / 1,230" (items.load), with what is not known as items.loadUnknown; null if neither is known. */
export function loadText(l: Load | null | undefined): string | null {
  if (!l || (l.weight == null && l.capacity == null)) return null
  const unknown = t('items.loadUnknown')
  return t('items.load', {
    weight: l.weight == null ? unknown : num(l.weight, 1),
    capacity: l.capacity == null ? unknown : num(l.capacity, 1),
  })
}

/** How full (0–1; null when not known). */
export function loadShare(l: Load | null | undefined): number | null {
  if (l?.weight == null || !l.capacity) return null
  return Math.min(1, Math.max(0, l.weight / l.capacity))
}

/** Whether anything at all is known of our character. */
export function known(c: Character | null): boolean {
  return !!c && (c.name != null || c.equipmentKnown || c.bag != null)
}

/** Where items are kept: the bag and the two storages. */
export type Place = 'bag' | 'accountStorage' | 'characterStorage'

export type HeldItem = { key: number; count: number; name: string; icon: string; rune: boolean; rarity: Rarity }

/** What is kept in a place, with names and icons (an item not named is shown by its key), most first. */
export function heldItems(
  inv: InventoryState | null | undefined,
  place: Place,
  items: Record<number, ItemLabel>,
): HeldItem[] {
  return (inv?.items ?? [])
    .filter((x) => x[place] > 0)
    .map((x) => {
      const info = items[x.key]
      return {
        key: x.key,
        count: x[place],
        name: info?.name ?? '',
        icon: info?.icon ?? '',
        rune: info?.rune ?? false,
        rarity: info?.rarity ?? 'unknown',
      }
    })
    .sort((a, b) => b.count - a.count || a.key - b.key)
}

export type HeldMoney = { money: number; amount: number; name: string; icon: string; rune: boolean }

/** The wallet as told, with each money's name and icon. */
export function wallet(inv: InventoryState | null | undefined, moneys: Record<number, ItemLabel>): HeldMoney[] {
  return (inv?.wallet ?? []).map((m) => {
    const info = moneys[m.money]
    return {
      money: m.money,
      amount: m.amount,
      name: info?.name ?? '',
      icon: info?.icon ?? '',
      rune: info?.rune ?? false,
    }
  })
}

/** Every money a wallet was seen to hold, of any character (the ones that can be shown), in order. */
export function seenMoneys(characters: { records?: { inventory: InventoryState | null } | null }[]): number[] {
  const s = new Set<number>()
  for (const c of characters) for (const m of c.records?.inventory?.wallet ?? []) s.add(m.money)
  return [...s].sort((a, b) => a - b)
}
