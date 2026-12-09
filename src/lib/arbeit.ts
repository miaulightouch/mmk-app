// The character's part-time job board: the jobs on it, where each is, and when it is renewed. The board is as last
// told: past its renewal it is of the time before (the game gives other jobs then).
import { N, type Key } from '@/lib/i18n'
import type { ArbeitDifficulty, ArbeitKind, ArbeitStatus, GameNames, PlaceSpot, Records } from '@/types'

export type ArbeitRow = {
  quest: number
  title: string
  npc: string
  /** Its giver's portrait (`IconKind::Npc`; empty: none). */
  npcIcon: string
  place: string
  /** Where its giver (or the moon gate it sends you to) stands, if known. */
  spot: PlaceSpot | null
  /** What it is about, as the game shows it (empty for some). */
  reward: string
  kind: ArbeitKind
  difficulty: ArbeitDifficulty
  status: ArbeitStatus
  rewarded: boolean
  /** When it must be done by (Unix seconds; 0: no limit or not accepted). */
  deadline: number
}

export type ArbeitBoard = {
  rows: ArbeitRow[]
  done: number
  /** When it is renewed next (Unix seconds; 0: not known). */
  next: number
  /** Renewed since it was told: what is here is of the board before. */
  stale: boolean
}

export const DIFFICULTY: Record<Exclude<ArbeitDifficulty, 'unknown'>, Key> = {
  easy: N('quests.easy'),
  normal: N('quests.normal'),
  hard: N('quests.hard'),
}
export const STATUS: Record<ArbeitStatus, Key> = {
  open: N('quests.open'),
  accepted: N('quests.progress'),
  done: N('common.done'),
}

/**
 * A title as shown: the game's own `$...$` markers filled in. An NPC's (`$npc,<internal name>$`) becomes its name;
 * the others (a moon gate's, a place's or an item's name, filled in by the game in ways not known yet) an ellipsis.
 */
export function shownTitle(t: string, npcs: Record<string, string> = {}): string {
  return t.replace(/\$([^$]*)\$/g, (_, m: string) => {
    const [kind, name] = m.split(',').map((s) => s.trim())
    return (kind?.toLowerCase() === 'npc' && name && npcName(npcs, name)) || '…'
  })
}

/** An NPC's name: of that internal name, or else of the first of its variants (`Duncan` → `Duncan_Male`). */
function npcName(npcs: Record<string, string>, internal: string): string | undefined {
  if (npcs[internal]) return npcs[internal]
  const v = Object.keys(npcs)
    .filter((k) => k.startsWith(`${internal}_`))
    .sort()[0]
  return v && npcs[v]
}

/** The moon gate a job's title names (`$moongate, <name>$`): where a scouting job sends you; none for the others. */
export function titleGate(title: string): string | undefined {
  return /\$\s*moongate\s*,\s*([^$,\s]+)\s*\$/i.exec(title)?.[1]
}

const ORDER: Record<ArbeitStatus, number> = { accepted: 0, open: 1, done: 2 }

export function arbeitBoard(
  r: Records,
  names: Pick<GameNames, 'arbeits' | 'arbeitRenewMinutes' | 'npcs'> & Partial<Pick<GameNames, 'placeSpots'>>,
  now: number,
): ArbeitBoard | null {
  const b = r.arbeit
  if (!b) return null
  const rows = b.jobs
    .map((j) => {
      const info = names.arbeits[j.quest]
      const gate = titleGate(info?.title || j.title)
      return {
        quest: j.quest,
        title: shownTitle(info?.title || j.title, names.npcs),
        npc: names.npcs[j.npc] || info?.npc || '',
        npcIcon: j.npcIcon,
        place: info?.place ?? '',
        spot: names.placeSpots?.[gate ?? j.npc] ?? null,
        reward: info?.reward ?? '',
        kind: info?.kind ?? 'unknown',
        difficulty: info?.difficulty ?? 'unknown',
        status: j.status,
        rewarded: j.rewarded,
        deadline: j.deadline,
      }
    })
    .sort((a, c) => ORDER[a.status] - ORDER[c.status])
  const next = b.renewed && names.arbeitRenewMinutes ? b.renewed + names.arbeitRenewMinutes * 60 : 0
  return { rows, done: rows.filter((x) => x.status === 'done').length, next, stale: next > 0 && now >= next }
}
