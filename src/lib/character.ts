// What the character page shows of our character (views/CharacterPage.vue): its gear in two columns as the game lays
// it out around the character, what it is doing, and how much it carries.
import { N } from '@/lib/i18n'
import { questText } from '@/lib/quests'
import type {
  Activity,
  Character,
  EquipSlot,
  GameNames,
  Gear,
  InventoryState,
  ItemInfo,
  Load,
  Rarity,
  QuestState,
} from '@/types'

/** The gear's two columns, top to bottom. */
export const LEFT: EquipSlot[] = ['weapon', 'head', 'top', 'bottom', 'gloves']
export const RIGHT: EquipSlot[] = ['shoes', 'necklace', 'ring1', 'ring2', 'emblem']

export const SLOT_NAMES: Record<EquipSlot, string> = {
  weapon: N('武器'),
  head: N('頭部'),
  top: N('上衣'),
  bottom: N('下衣'),
  gloves: N('手套'),
  shoes: N('鞋子'),
  necklace: N('項鍊'),
  ring1: N('戒指 1'),
  ring2: N('戒指 2'),
  emblem: N('徽章'),
  other: N('其他'),
}

export const ACTIVITIES: Record<Activity, { text: string; tone: string }> = {
  unknown: { text: N('未知'), tone: 'text-muted' },
  idle: { text: N('閒置'), tone: 'text-muted' },
  combat: { text: N('戰鬥中'), tone: 'text-bad' },
  gathering: { text: N('採集中'), tone: 'text-good' },
  fishing: { text: N('釣魚中'), tone: 'text-good' },
  crafting: { text: N('製作中'), tone: 'text-warn' },
  riding: { text: N('騎乘中'), tone: 'text-accent' },
  resting: { text: N('休息中'), tone: 'text-muted' },
  down: { text: N('倒地'), tone: 'text-bad' },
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

/** "869.7 / 1,230", with what is not known as "?"; null if neither is. */
export function loadText(l: Load | null | undefined): string | null {
  if (!l || (l.weight == null && l.capacity == null)) return null
  const w = l.weight == null ? '?' : num(l.weight, 1)
  const c = l.capacity == null ? '?' : num(l.capacity, 1)
  return `${w} / ${c}`
}

/** How full (0–1; null when not known). */
export function loadShare(l: Load | null | undefined): number | null {
  if (l?.weight == null || !l.capacity) return null
  return Math.min(1, Math.max(0, l.weight / l.capacity))
}

/** Whether anything at all is known of our character. */
export function known(c: Character | null): boolean {
  return !!c && (c.name != null || c.equipmentKnown || c.activity !== 'unknown' || c.bag != null)
}

/** Where items are kept: the bag and the two storages. */
export type Place = 'bag' | 'accountStorage' | 'characterStorage'

export type HeldItem = { key: number; count: number; name: string; icon: string; rune: boolean; rarity: Rarity }

/** What is kept in a place, with names and icons (an item not named is shown by its key), most first. */
export function heldItems(
  inv: InventoryState | null | undefined,
  place: Place,
  items: Record<number, ItemInfo>,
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
export function wallet(inv: InventoryState | null | undefined, moneys: Record<number, ItemInfo>): HeldMoney[] {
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

/** Counts of each accepted quest's objectives, to tell which one moved last. */
export type QuestCounts = Map<number, string>

export function questCounts(quests: QuestState[] | null | undefined): QuestCounts {
  return new Map(
    (quests ?? [])
      .filter((q) => q.status === 'accepted')
      .map((q) => [q.instance, q.objectives.map((o) => o.count).join(',')]),
  )
}

/** The accepted quest whose objectives moved between two tellings (none: none did, or it was the first). */
export function movedQuest(before: QuestCounts | null, now: QuestCounts): number | null {
  if (!before) return null
  for (const [instance, counts] of now) {
    const was = before.get(instance)
    if (was != null && was !== counts) return instance
  }
  for (const instance of now.keys()) if (!before.has(instance)) return instance
  return null
}

/** Which kinds of quest one is likelier on, first. */
const ON: Record<QuestState['kind'], number> = { main: 0, side: 1, event: 2, lowMain: 3, unknown: 4 }

/**
 * The quest the character is on, as best told: the game says nothing of which one is tracked, so it is the one whose
 * objectives moved last (`recent`), or else the first accepted one still to be done: the main story, then side quests,
 * events, and the weekly goals last (always there, seldom what one is on).
 */
export function activeQuest(quests: QuestState[] | null | undefined, recent: number | null): QuestState | null {
  const accepted = (quests ?? []).filter((q) => q.status === 'accepted')
  const open = (q: QuestState) => q.objectives.some((o) => o.goal > 0 && o.count < o.goal)
  return (
    accepted.find((q) => q.instance === recent && open(q)) ??
    accepted.filter(open).sort((a, b) => ON[a.kind] - ON[b.kind])[0] ??
    null
  )
}

/** A quest as one line: its step (or title), then the objective at hand and how far it is ("採集：採 某物 0/10"). */
export function questLine(q: QuestState, names: Pick<GameNames, 'npcs' | 'questWords'>): string {
  const text = (x: string) => questText(x, names.npcs, names.questWords ?? {})
  const head = text(q.stepTitle) || text(q.title)
  const o = q.objectives.find((o) => o.goal > 0 && o.count < o.goal) ?? q.objectives[0]
  const what = o ? [text(o.text), o.goal > 0 ? `${o.count}/${o.goal}` : ''].filter(Boolean).join(' ') : ''
  return [head, what].filter(Boolean).join('：')
}
