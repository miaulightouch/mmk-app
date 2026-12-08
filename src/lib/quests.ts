// The character's quests as the game's quest log lists them (not the part-time jobs: lib/arbeit.ts): in progress, then
// those not accepted yet, then those done. The texts are as the game told them, with its own markers filled in or
// taken out. As last told: the log changes when the character is next online.
import type { GameNames, QuestKind, QuestState, QuestStatus, Records } from '@/types'
import { N } from '@/lib/i18n'

export type QuestObjective = { text: string; count: number; goal: number; done: boolean }

export type QuestRow = {
  instance: number
  kind: QuestKind
  title: string
  description: string
  npc: string
  status: QuestStatus
  stepTitle: string
  objectives: QuestObjective[]
  /** When it must be done by (Unix seconds; 0: no limit or not accepted). */
  deadline: number
  /** Past its deadline, as of now. */
  expired: boolean
  repeatable: boolean
  rewarded: boolean
}

export type QuestGroup = { key: QuestStatus; title: string; rows: QuestRow[] }

/** The log's groups, named as the client names them. */
const GROUP: Record<QuestStatus, string> = { accepted: N('進行中'), open: N('接取前'), done: N('完成') }
const ORDER: QuestStatus[] = ['accepted', 'open', 'done']
/** The game's own order of the kinds: the main story first. */
const KIND: Record<QuestKind, number> = { main: 0, lowMain: 1, side: 2, event: 3, unknown: 4 }

/**
 * A text as shown: the game's markers filled in or taken out. An NPC's (`%npc,<internal name>%`, or `$npc,…$`)
 * becomes its name; one with no kind is its word; the others (an item's, a place's: filled in by the game in ways
 * not known yet) an ellipsis; its
 * `<color=…>` / `<custom=…/>` tags go.
 */
export function questText(s: string, npcs: Record<string, string> = {}): string {
  return s
    .replace(/<[^>]*>/g, '')
    .replace(/[%$]([^%$]*)[%$]/g, (_, m: string) => {
      // A marker with no kind (`%武器%`) is a word the game fills in with itself.
      if (!m.includes(',')) return m.trim() || '…'
      const [kind, name] = m.split(',').map((x) => x.trim())
      return (kind?.toLowerCase() === 'npc' && name && npcName(npcs, name)) || '…'
    })
    .replace(/\\n/g, '\n')
    .trim()
}

/** An NPC's name: of that internal name, or else of the first of its variants (`Duncan` → `Duncan_Male`). */
function npcName(npcs: Record<string, string>, internal: string): string | undefined {
  if (npcs[internal]) return npcs[internal]
  const v = Object.keys(npcs)
    .filter((k) => k.startsWith(`${internal}_`))
    .sort()[0]
  return v && npcs[v]
}

function row(q: QuestState, npcs: Record<string, string>, now: number): QuestRow {
  return {
    instance: q.instance,
    kind: q.kind,
    title: questText(q.title, npcs),
    description: questText(q.description, npcs),
    npc: npcs[q.npc] || npcName(npcs, q.npc) || '',
    status: q.status,
    stepTitle: questText(q.stepTitle, npcs),
    objectives: q.objectives.map((o) => ({
      text: questText(o.text, npcs),
      count: o.count,
      goal: o.goal,
      done: o.goal > 0 ? o.count >= o.goal : false,
    })),
    deadline: q.deadline,
    expired: q.deadline > 0 && now >= q.deadline && q.status === 'accepted',
    repeatable: q.repeatable,
    rewarded: q.rewarded,
  }
}

/** The log of a character's records; `null` when none was told yet. */
export function questLog(r: Records, names: Pick<GameNames, 'npcs'>, now: number): QuestGroup[] | null {
  if (!r.quests) return null
  const rows = r.quests.map((q) => row(q, names.npcs, now))
  return ORDER.map((key) => ({
    key,
    title: GROUP[key],
    rows: rows.filter((x) => x.status === key).sort((a, b) => KIND[a.kind] - KIND[b.kind]),
  })).filter((g) => g.rows.length)
}

/** What fraction of its objectives is done (0–1; objectives without a known goal count as none). */
export function questProgress(q: QuestRow): number {
  if (q.status === 'done') return 1
  const known = q.objectives.filter((o) => o.goal > 0)
  if (!known.length) return 0
  return known.reduce((s, o) => s + Math.min(1, o.count / o.goal), 0) / known.length
}
