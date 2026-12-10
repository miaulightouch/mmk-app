// The character's quests as the game's quest log lists them (not the part-time jobs: lib/arbeit.ts): in progress, then
// those not accepted yet, then those done. The texts are as the game told them, with its own markers filled in or
// taken out. As last told: the log changes when the character is next online.
import type { ArbeitBoard, ArbeitRow } from '@/lib/arbeit'
import { DIFFICULTY } from '@/lib/arbeit'
import { N, t, type Key } from '@/lib/i18n'
import type { GameNames, QuestKind, QuestState, QuestStatus, Records } from '@/types'

export type QuestObjective = { text: string; count: number; goal: number; done: boolean }

/** Where a quest or a job is, in the words of the client's quest log (`ready` is ours: the client's has none). */
export type QuestPhase = 'open' | 'accepted' | 'ready' | 'done'
export const PHASE: Record<QuestPhase, Key> = {
  open: N('quests.notAccepted'),
  accepted: N('quests.progress'),
  ready: N('quests.ready'),
  done: N('quests.completed'),
}

export type QuestRow = {
  /** Its quest (the client's id): what tells the quests of a log apart. */
  quest: number
  instance: number
  kind: QuestKind
  /** A part-time job (not a quest of the log): what its fallback icon shows when the giver has no portrait. */
  job?: boolean
  title: string
  description: string
  /** Where it is: not accepted, in progress, ready to be finished (every objective met: INFERRED from the counts) or done. */
  phase: QuestPhase
  /** Its giver's portrait (`IconKind::Npc`; '': none known). */
  icon: string
  /** Small labels under the title: its kind of quest, or a job's difficulty and what it is about. */
  tags: string[]
  /** The line under the title: who gives it, and where it is at. */
  sub: string
  status: QuestStatus
  objectives: QuestObjective[]
  /** When it must be done by (Unix seconds; 0: no limit or not accepted). */
  deadline: number
  /** Past its deadline, as of now. */
  expired: boolean
  repeatable: boolean
  rewarded: boolean
  /** The filter it falls under; none for a quest that is not a side quest (they match none of the filters). */
  filter: QuestFilter | null
}

/** The quest log's own filters by kind of quest, as the client names them (its QuestCardFilterItem). Essential (an epic
 * quest that others need first) is not told apart from epic: which they are is not read yet. */
/** `open` is not a kind: it picks the quests not accepted yet, whatever their kind. */
export type QuestFilter = 'open' | 'epic' | 'character' | 'guide' | 'repeat' | 'etc'
export const FILTERS: { key: QuestFilter; title: Key }[] = [
  { key: 'open', title: N('quests.notAccepted') },
  { key: 'epic', title: N('quests.epic') },
  { key: 'character', title: N('common.character') },
  { key: 'guide', title: N('quests.guide') },
  { key: 'repeat', title: N('quests.quests') },
  { key: 'etc', title: N('quests.regular') },
]
/** What the client does with a side quest's category (QuestSideCategory), as its filter does (read from its code). */
const FILTER_OF: Record<string, QuestFilter> = {
  Epic: 'epic',
  Character: 'character',
  Guide: 'guide',
  Repeat: 'repeat',
}

export type QuestGroup = { key: QuestStatus; title: Key; rows: QuestRow[] }

/** The log's groups, named as the client names them. */
const GROUP: Record<QuestStatus, Key> = { accepted: N('quests.progress'), open: N('quests.notAccepted'), done: N('common.done') }
const ORDER: QuestStatus[] = ['accepted', 'open', 'done']
/** The game's own order of the kinds: the main story first. */
const KIND: Record<QuestKind, number> = { main: 0, lowMain: 1, side: 2, event: 3, unknown: 4 }

/**
 * A text as shown: the game's markers filled in or taken out. An NPC's (`%npc,<internal name>%`, or `$npc,…$`)
 * becomes its name; a town's or a quest item's is the name the client gives it (`GameNames.questWords`); one with
 * no kind is its word; the others (an item's: filled in by the game in ways not known yet) an ellipsis; its
 * `<color=…>` / `<custom=…/>` tags go.
 */
export function questText(
  s: string,
  npcs: Record<string, string> = {},
  words: Record<string, string> = {},
  depth = 0,
): string {
  return s
    .replace(/<[^>]*>/g, '')
    .replace(/[%$]([^%$]*)[%$]/g, (_, m: string) => {
      // A marker with no kind (`%武器%`) is a word the game fills in with itself.
      if (!m.includes(',')) return m.trim() || '…'
      const [kind = '', ...args] = m.split(',').map((x) => x.trim())
      const k = kind.toLowerCase()
      if (k === 'npc') return (args[0] && npcName(npcs, args[0])) || '…'
      // A quest item is named by the last of its arguments (its quest's name comes first).
      // A rune's tier is a star and its number (the client's `NoRichText_RuneTierFormat`: `★{0}`).
      if (k === 'runetier') return `★${args.at(-1) ?? ''}`
      const w = words[`${k},${k === 'fakeitem' ? args.at(-1) : args.join(',')}`]
      // An item's name can hold a marker of its own (a rune's tier).
      return w ? (depth < 2 ? questText(w, npcs, words, depth + 1) : w) : '…'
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

/** Where a quest is: its objectives all met but it not yet done is ready to be finished. */
function phase(q: QuestState): QuestPhase {
  if (q.status !== 'accepted') return q.status
  return q.objectives.length > 0 && q.objectives.every((o) => o.goal > 0 && o.count >= o.goal) ? 'ready' : 'accepted'
}

function row(
  q: QuestState,
  npcs: Record<string, string>,
  words: Record<string, string>,
  categories: Record<string, string>,
  now: number,
): QuestRow {
  const text = (x: string) => questText(x, npcs, words)
  return {
    quest: q.quest,
    instance: q.instance,
    kind: q.kind,
    title: text(q.title),
    description: text(q.description),
    phase: phase(q),
    icon: q.npcIcon,
    tags: [
      FILTERS.find((f) => f.key === (categories[q.name] ? (FILTER_OF[categories[q.name]!] ?? 'etc') : null))?.title,
    ]
      .filter((x): x is Key => !!x)
      .map((x) => t(x)),
    sub: [npcs[q.npc] || npcName(npcs, q.npc) || '', text(q.stepTitle)].filter(Boolean).join('・'),
    status: q.status,
    objectives: q.objectives.map((o) => ({
      text: text(o.text),
      count: o.count,
      goal: o.goal,
      done: o.goal > 0 ? o.count >= o.goal : false,
    })),
    deadline: q.deadline,
    expired: q.deadline > 0 && now >= q.deadline && q.status === 'accepted',
    repeatable: q.repeatable,
    rewarded: q.rewarded,
    filter: categories[q.name] ? (FILTER_OF[categories[q.name]!] ?? 'etc') : null,
  }
}

/** The log of a character's records; `null` when none was told yet. */
export function questLog(
  r: Records,
  names: Pick<GameNames, 'npcs' | 'questWords' | 'questCategories'>,
  now: number,
  filter: QuestFilter | null = null,
): QuestGroup[] | null {
  if (!r.quests) return null
  const rows = r.quests
    .map((q) => row(q, names.npcs, names.questWords ?? {}, names.questCategories ?? {}, now))
    .filter((x) => !filter || (filter === 'open' ? x.status === 'open' : x.filter === filter))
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

/**
 * The part-time jobs in the shape of the log, so that both show alike: a job is on the board (`open`), taken
 * (`accepted`, with the time it must be done by) or done; what it is about is its one objective, which the game
 * tells no progress of.
 */
export function arbeitLog(b: ArbeitBoard, now: number, here = '', at: Standing | null = null): QuestGroup[] {
  const row = (j: ArbeitRow): QuestRow => ({
    quest: j.quest,
    instance: 0,
    kind: 'unknown',
    job: true,
    title: j.title,
    description: '',
    sub: [j.npc, j.place, metres(j, at)].filter(Boolean).join('・'),
    status: j.status === 'accepted' ? 'accepted' : j.status === 'done' ? 'done' : 'open',
    phase: j.status,
    icon: j.npcIcon,
    tags: [j.difficulty === 'unknown' ? '' : t(DIFFICULTY[j.difficulty]), j.reward].filter(Boolean),
    objectives: [],
    deadline: j.deadline,
    expired: j.deadline > 0 && now >= j.deadline && j.status === 'accepted',
    repeatable: false,
    rewarded: j.rewarded,
    filter: null,
  })
  // Those whose place is known in the zone the character is in come first, the nearest first. One whose place is
  // known to be in another zone goes after them whatever its text says (by key, not by name); only those with no
  // known place are placed by the text, in the same town first; the rest keep the board's order (stable sort).
  const rank = (j: ArbeitRow) => {
    if (distance(j, at) != null) return 0
    if (j.spot && at) return 2
    return inTown(j.place, here) ? 1 : 2
  }
  const rows = [...b.rows]
    .sort((a, c) => rank(a) - rank(c) || (distance(a, at) ?? 0) - (distance(c, at) ?? 0))
    .map(row)
  return ORDER.map((key) => ({ key, title: GROUP[key], rows: rows.filter((x) => x.status === key) })).filter(
    (g) => g.rows.length,
  )
}

/**
 * Whether a job's place (the client's text: the town, then a building or spot: `堤爾克那食品店`) is in the zone the
 * character is in (its name: `堤爾克那`). INFERRED from the texts alone: the client's tables hold no coordinates for
 * places, so this is by name (they share their first two characters or more), not by distance.
 */
export function inTown(place: string, zone: string): boolean {
  if (!place || !zone) return false
  let n = 0
  while (n < place.length && n < zone.length && place[n] === zone[n]) n++
  return n >= 2
}

/** Where our character stands (`Character`): the zone's key and the metres on its plane. */
export type Standing = { zone: number; x: number; y: number }

/** Metres from where the character stands to a job's place, when both are in the same zone; else `null`. */
export function distance(j: ArbeitRow, at: Standing | null): number | null {
  if (!at || !j.spot || j.spot.zone !== at.zone) return null
  return Math.hypot(j.spot.x - at.x, j.spot.y - at.y)
}

/** The distance as shown: down to 5 m, as the game's own board shows it (INFERRED from one job: 54.7 m shown as 50). */
function metres(j: ArbeitRow, at: Standing | null): string {
  const d = distance(j, at)
  return d == null ? '' : `${Math.floor(d / 5) * 5}m`
}
