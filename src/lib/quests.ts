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
  Standing,
  QuestFilter as GameFilter,
  QuestKind,
  QuestPhase,
  QuestRow as QuestNow,
  QuestStatus,
} from '@/types'

export type QuestGoal = { text: string; count: number; goal: number; done: boolean }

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
  /** How far a job is, marked as estimated ('': not known, or a quest): the game does not send it, the
   * distance is worked out by a rule INFERRED from its readings (see `distance`). */
  far: string
  status: QuestStatus
  objectives: QuestGoal[]
  /** When it must be done by (Unix seconds; 0: no limit or not accepted). */
  deadline: number
  /** Past its deadline, as of now. */
  expired: boolean
  repeatable: boolean
  rewarded: boolean
  /** The filter it falls under; none for a quest that is not a side quest (they match none of the filters). */
  filter: QuestFilter | null
}

/** The quest log's own filters by kind of quest, as the client names them. Essential (an epic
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
export type QuestSection = { key: QuestStatus; title: Key; rows: QuestRow[] }

/** The log's groups, named as the client names them. */
const GROUP: Record<QuestStatus, Key> = { accepted: N('quests.progress'), open: N('quests.notAccepted'), done: N('common.done') }
const ORDER: QuestStatus[] = ['accepted', 'open', 'done']
/** The game's own order of the kinds: the main story first. */
const KIND: Record<QuestKind, number> = { main: 0, subMain: 1, side: 2, event: 3, unknown: 4 }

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
    far: '',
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
export function questLog(quests: QuestNow[] | null, filter: QuestFilter | null = null): QuestSection[] | null {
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
): QuestSection[] {
  const spot = (j: ArbeitRow) => spots[j.spot] ?? null
  const row = (j: ArbeitRow): QuestRow => ({
    quest: j.quest,
    instance: 0,
    kind: 'unknown',
    job: true,
    title: shownText(j.title),
    description: '',
    sub: [j.npc, j.place].filter(Boolean).join(t('common.sep')),
    far: metres(far(j)),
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
  // Those whose distance is known come first, the nearest first; the rest keep the board's order (stable sort). No
  // ranking by the place's text: the client gives a job's place as text only.
  const gates = Object.values(spots).filter((s) => s.gate)
  const far = (j: ArbeitRow) => distance(spot(j), at, gates)
  const rank = (j: ArbeitRow) => (far(j) != null ? 0 : 1)
  const rows = [...b.rows]
    .sort((a, c) => rank(a) - rank(c) || (far(a) ?? 0) - (far(c) ?? 0))
    .map(row)
  return ORDER.map((key) => ({ key, title: GROUP[key], rows: rows.filter((x) => x.status === key) })).filter(
    (g) => g.rows.length,
  )
}

/**
 * Metres from where the character stands to a job's place (`spot`), as the game's job board counts them (INFERRED
 * from eleven readings on 12-10, same zone and across zones; not checked on every zone): straight to the moon gate of
 * our zone nearest us, nothing for the jump, then straight from the moon gate of the place's zone nearest the place;
 * in the same zone, straight when that is shorter. `null`: not known (no place, no standing, or another zone and a
 * zone without a known gate).
 */
export function distance(spot: PlaceSpot | null, at: Standing | null, gates: PlaceSpot[] = []): number | null {
  if (!at || !spot) return null
  const nearest = (p: { zone: number; x: number; y: number }) =>
    gates.filter((g) => g.zone === p.zone).reduce<number | null>((m, g) => {
      const d = Math.hypot(g.x - p.x, g.y - p.y)
      return m == null || d < m ? d : m
    }, null)
  const out = nearest(at)
  const into = nearest(spot)
  const through = out == null || into == null ? null : out + into
  if (spot.zone !== at.zone) return through
  const straight = Math.hypot(spot.x - at.x, spot.y - at.y)
  return through == null ? straight : Math.min(straight, through)
}

/** The distance as shown: down to 5 m, as the game's own board shows it (INFERRED from the readings: see `distance`),
 * and said to be an estimate. */
function metres(d: number | null): string {
  return d == null ? '' : t('quests.distanceAbout', { m: Math.floor(d / 5) * 5 })
}
