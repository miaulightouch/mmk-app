// The character's quests as the game's quest log lists them, and its part-time jobs in the same shape: in progress,
// then those not accepted yet, then those done. Where each stands and its texts the app works out by the game's
// rules (src-tauri/src/rules.rs: `QuestRow`, `ArbeitBoard`); here they are put in the log's groups and words. As last
// told: the log changes when the character is next online.
import { DIFFICULTY } from '@/lib/arbeit'
import { shownText } from '@/lib/gameText'
import { N, t, type Key } from '@/lib/i18n'
import type {
  ArbeitBoard,
  ArbeitRow,
  PlaceSpot,
  QuestFilter as GameFilter,
  QuestKind,
  QuestPhase,
  QuestRow as QuestNow,
  QuestStatus,
} from '@/types'

export type QuestObjective = { text: string; count: number; goal: number; done: boolean }

export type { QuestPhase }
/** Where a quest or a job is, in the words of the client's quest log (`ready` is ours: the client's has none). */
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
export type QuestFilter = 'open' | GameFilter
export const FILTERS: { key: QuestFilter; title: Key }[] = [
  { key: 'open', title: N('quests.notAccepted') },
  { key: 'epic', title: N('quests.epic') },
  { key: 'character', title: N('common.character') },
  { key: 'guide', title: N('quests.guide') },
  { key: 'repeat', title: N('quests.quests') },
  { key: 'etc', title: N('quests.regular') },
]
export type QuestGroup = { key: QuestStatus; title: Key; rows: QuestRow[] }

/** The log's groups, named as the client names them. */
const GROUP: Record<QuestStatus, Key> = { accepted: N('quests.progress'), open: N('quests.notAccepted'), done: N('common.done') }
const ORDER: QuestStatus[] = ['accepted', 'open', 'done']
/** The game's own order of the kinds: the main story first. */
const KIND: Record<QuestKind, number> = { main: 0, lowMain: 1, side: 2, event: 3, unknown: 4 }

function row(q: QuestNow): QuestRow {
  return {
    quest: q.quest,
    instance: q.instance,
    kind: q.kind,
    title: shownText(q.title),
    description: shownText(q.description),
    phase: q.phase,
    icon: q.icon,
    tags: [FILTERS.find((f) => f.key === q.filter)?.title].filter((x): x is Key => !!x).map((x) => t(x)),
    sub: [q.npc, shownText(q.stepTitle)].filter(Boolean).join(t('common.sep')),
    status: q.status,
    objectives: q.objectives.map((o) => ({ text: shownText(o.text), count: o.count, goal: o.goal, done: o.done })),
    deadline: q.deadline,
    expired: q.expired,
    repeatable: q.repeatable,
    rewarded: q.rewarded,
    filter: q.filter,
  }
}

/** The log of a character's quests as they stand (`CharacterNow.quests`); `null` when none was told yet. */
export function questLog(quests: QuestNow[] | null, filter: QuestFilter | null = null): QuestGroup[] | null {
  if (!quests) return null
  const rows = quests
    .map(row)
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
export function arbeitLog(
  b: ArbeitBoard,
  spots: Record<string, PlaceSpot> = {},
  at: Standing | null = null,
): QuestGroup[] {
  const spot = (j: ArbeitRow) => spots[j.spot] ?? null
  const row = (j: ArbeitRow): QuestRow => ({
    quest: j.quest,
    instance: 0,
    kind: 'unknown',
    job: true,
    title: shownText(j.title),
    description: '',
    sub: [j.npc, j.place, metres(spot(j), at)].filter(Boolean).join(t('common.sep')),
    status: j.status === 'accepted' ? 'accepted' : j.status === 'done' ? 'done' : 'open',
    phase: j.status,
    icon: j.npcIcon,
    tags: [j.difficulty === 'unknown' ? '' : t(DIFFICULTY[j.difficulty]), j.reward].filter(Boolean),
    objectives: [],
    deadline: j.deadline,
    expired: j.expired,
    repeatable: false,
    rewarded: j.rewarded,
    filter: null,
  })
  // Those whose place is known in the zone the character is in come first, the nearest first; the rest keep the
  // board's order (stable sort). No ranking by the place's text: the client gives a job's place as text only.
  const rank = (j: ArbeitRow) => (distance(spot(j), at) != null ? 0 : 1)
  const rows = [...b.rows]
    .sort((a, c) => rank(a) - rank(c) || (distance(spot(a), at) ?? 0) - (distance(spot(c), at) ?? 0))
    .map(row)
  return ORDER.map((key) => ({ key, title: GROUP[key], rows: rows.filter((x) => x.status === key) })).filter(
    (g) => g.rows.length,
  )
}

/** Where our character stands (`Character`): the zone's key and the metres on its plane. */
export type Standing = { zone: number; x: number; y: number }

/** Metres from where the character stands to a job's place (`spot`), when both are in the same zone; else `null`. */
export function distance(spot: PlaceSpot | null, at: Standing | null): number | null {
  if (!at || !spot || spot.zone !== at.zone) return null
  return Math.hypot(spot.x - at.x, spot.y - at.y)
}

/** The distance as shown: down to 5 m, as the game's own board shows it (INFERRED from one job: 54.7 m shown as 50). */
function metres(spot: PlaceSpot | null, at: Standing | null): string {
  const d = distance(spot, at)
  return d == null ? '' : `${Math.floor(d / 5) * 5}m`
}
