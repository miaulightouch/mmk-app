import { invoke } from '../remote'

export interface SourceKey {
  process: string
  source: string
}

export type ReadTarget = { session: SourceKey } | { saved: string } | { shared: { saved: string; region: number; alias: number } }

export interface Entry {
  region?: number
  alias?: number
  id: string
  savedNs: string
  firstNs: string
  endNs: string
  throughNs: string
  damage: string
  dps: number | null
  version: string
  complete: boolean
}

export function targetKey(target?: ReadTarget) {
  if (!target) return
  if ('shared' in target) return `shared/${target.shared.region}/${target.shared.alias}/${target.shared.saved}`
  return 'saved' in target ? 'saved/' + target.saved : target.session.process + '/' + target.session.source
}

export interface SourceSummary {
  accountConfirmed?: boolean
  historyVisit?: string
  /** Source progress can advance within one combat snapshot version. */
  observedThroughNs?: string | null
  target: ReadTarget
  version: string
  region: number
  ended: boolean
  completeness: 'unknown' | 'complete' | 'incomplete'
}

/** Source nanoseconds, inclusive start and exclusive end (up to 2^63). Omit for all events. */
export interface TimeRange {
  startNs: string
  endNs: string
}

/** A single encounter in the requested source version. */
export interface EncounterSelector {
  target: ReadTarget
  version: string
  firstTsNs: string
  firstIngestOrder: string
}

export interface Cursor {
  playheadNs?: string
  throughPlayhead?: boolean
  observedThroughNs?: string
  progressTag?: string
  encounter?: EncounterSelector
  target: ReadTarget
  range: TimeRange | null
  version: string
  offset: number
  newestFirst?: boolean
}

export interface Query {
  playheadNs?: string
  /** For playback, range.endNs is one past the last included instant.
   * Only that instant, not the exclusive boundary, counts toward DPS. */
  throughPlayhead?: boolean
  /** Optional range must lie wholly inside this encounter. */
  encounter?: EncounterSelector
  target: ReadTarget
  range?: TimeRange | null
  version?: string | null
  cursor?: Cursor | null
  limit?: number
  newestFirst?: boolean
}

type Activity =
  | { kind: 'unknown' }
  | { kind: 'synthetic'; seq: string }
  | {
      kind: 'entity'
      instanceId: string
      action: number
      entityKind: number
      ownerInstanceId: string | null
      isLocal: boolean | null
    }
  | { kind: 'zone'; zoneGeneration: string; zoneId: string | null }
  | { kind: 'healthObservation'; targetInstanceId: string; previousHp: string; currentHp: string }
  | {
      kind: 'skillCast'
      casterInstanceId: string
      skillId: string
      targetInstanceId: string | null
    }
  | {
      kind: 'effect'
      instanceId: string
      targetInstanceId: string
      casterInstanceId: string | null
      effectId: string | null
      action: number
      stacks: number | null
    }
  | { kind: 'skillEnhancement'; characterInstanceId: string; skillId: string; level: number }
  | {
      kind: 'hit'
      hitId: string
      revision: number
      attackerInstanceId: string | null
      targetInstanceId: string | null
      damage: string | null
      shieldAbsorbed: string | null
      estimated: boolean
      countable: boolean
      sourceKind: number
      sourceId: string | null
      flags: number[]
      observedFlags?: {
        critical: boolean
        strong: boolean
        rapid: boolean
        killed: boolean
        breakOccurred: boolean
      } | null
    }

export type Row = Activity & {
  tsNs: string
  /** Strictly increasing in arrival order within one snapshot. May have gaps. */
  ingestOrder: string
}

/** Sampled source timestamps, never event totals or invented bin edges. */
export interface EventMarks {
  casts: string[]
  effects: string[]
  healthObservations: string[]
}

/** Inclusive first and last qualifying hits, ordered by source time then ingestion. */
export interface EncounterSummary {
  firstTsNs: string
  firstIngestOrder: string
  lastTsNs: string
  lastIngestOrder: string
  /** Exclusive endpoint when the full idle period was observed. */
  idleEndNs: string | null
  end:
    | { reason: 'idle'; tsNs: string }
    /** Includes all events at the final timestamp, with no extra duration. */
    | { reason: 'recordingEof'; tsNs: string }
    | { reason: 'zone' | 'boss'; tsNs: string; ingestOrder: string }
    | null
  hits: number
}

export interface Metrics {
  damage: string | null
  estimatedDamage: string | null
  shieldAbsorbed: string | null
  hits: number
  casts: number
  share: number | null
  dps: number | null
  critical: number | null
  combo: number | null
  followUp: number | null
  strong: number | null
  rapid?: number | null
}

export interface PlayerStats extends Metrics {
  instanceId: string
  playerName?: string
  jobName?: string
  jobIcon?: string
}

export interface CompanionStats extends PlayerStats {
  ownerInstanceId: string | null
  party: Metrics | null
}

export interface Stats extends Metrics {
  companions?: CompanionStats[]
  unattributed: Metrics
  players: PlayerStats[]
  skills: (PlayerStats & { skillId: string; enhancementLevel?: number; skillName?: string; skillIcon?: string; slot?: number })[]
  ranking: PlayerStats[] | null
}

export interface HitDetail {
  observation?: {
    attack: string | null; damageAttack: string | null; defence: string | null; ratio: number | null
    active: {side: string; effect: string | null; caster: string | null; previous: number | null; count: number | null; elapsedMs: number; consumedBy: string | null}[]
  }
  /** Optional, independently evidenced by the producer. Never infer from nearby casts. */
  baseDamage?: string
  modifiers?: { name: string; damage: string }[]
  stacks?: { name: string; count: number; source: string | null; destination: string | null }[]
  target: ReadTarget
  version: string
  /** Current payload at the earliest observed revision's time and order. */
  current: Extract<Row, { kind: 'hit' }>
  /** One observed copy per revision in revision order, with its own timestamp. */
  revisions: HitDetail['current'][]
}

export type EncounterPoint = {
  tsNs: string
  ingestOrder: string
  /** Evidence at this point, independent of any later entity updates. */
  playerInstanceId: string | null
  partyMember?: boolean | null
  localInstanceId: string | null
} & (
  | { kind: 'hit'; hitId: string; damage: string; skillId: string | null; directTargetInstanceId?: string | null }
  | { kind: 'skillCast'; casterInstanceId: string; skillId: string }
)

interface Analysis {
  startNs: string
  endNs: string | null
  durationNs: string | null
  /** Full encounter boundary. A range changes the clock, not the settlement. */
  end: EncounterSummary['end']
  /** Only when the selection has a consistent, unique local player. */
  localInstanceId: string | null
  /** Every counted hit (including zero) and cast, in page order. */
  points: EncounterPoint[]
}

export interface EncounterData extends Analysis, SourceSummary {
  effects: Extract<Row, { kind: 'effect' }>[]
  playheadNs?: string
  /** Visible encounter extent before applying a narrower selection. */
  axisEndNs?: string
  encounter: EncounterSelector
  range: TimeRange | null
  stats: Stats
  synthetic: boolean
}

export interface Page extends SourceSummary {
  /** Latest start before range.endNs, including settled encounters outside these rows. */
  latestEncounter?: EncounterSelector | null
  analysis?: Analysis
  /** Full selection totals are sent on its first page only. */
  stats?: Stats
  encounter?: EncounterSelector
  /** Full spans overlapping this page. Adjacent pages can share an encounter. */
  encounters?: EncounterSummary[]
  battles?: EncounterSummary[]
  overview: EventMarks
  selectedMarks: EventMarks | null
  range: TimeRange | null
  /** Inclusive bounds of the entire source, even when filtering. */
  firstTsNs: string | null
  lastTsNs: string | null
  total: number
  synthetic: boolean
  hasHits: boolean
  /** Whether the whole source version has combat, even before the first visible hit. */
  hasEncounters: boolean
  casts: number
  trend: {
    tsNs: string
    events: number
    casts: number
    localCasts: number | null
    effects: number
    healthObservations: number
  }[]
  players: { instanceId: string; casts: number }[]
  skills: { casterInstanceId: string; skillId: string; casts: number }[]
  rows: Row[]
  nextCursor: Cursor | null
}

export type ReadError = 'stale' | 'notFound' | 'invalid' | 'unavailable'

export interface CombatClient {
  list(source?: SourceKey): Promise<Entry[]>
  remove(id: string, version: string): Promise<boolean>
  exportNumbers(id: string, version: string): Promise<boolean>
  getAutomaticHistory(): Promise<boolean>
  setAutomaticHistory(enabled: boolean): Promise<void>
  getFieldRecording(): Promise<boolean>
  setFieldRecording(enabled: boolean): Promise<void>
  current(): Promise<SourceSummary | null>
  query(request: Query): Promise<Page>
  hit(target: ReadTarget, hitId: string, version: string, playheadNs?: string): Promise<HitDetail>
  encounter(selector: EncounterSelector, range?: TimeRange | null, playheadNs?: string): Promise<EncounterData>
}

function sameTarget(a: ReadTarget, b: ReadTarget) {
  return targetKey(a) === targetKey(b)
}

export const combatClient: CombatClient = {
  list: source => source ? invoke('history_list', { source }) : invoke('history_list'),
  remove: (id, version) => invoke('history_remove', { id, version }),
  exportNumbers: (id, version) => invoke('history_export', { id, version }),
  getAutomaticHistory: () => invoke('combat_get_automatic_history'),
  setAutomaticHistory: enabled => invoke('combat_set_automatic_history', { enabled }),
  getFieldRecording: () => invoke('combat_get_field_recording'),
  setFieldRecording: enabled => invoke('combat_set_field_recording', { enabled }),
  current: () => invoke('combat_current'),
  query: (request) => invoke('combat_query', { request }),
  async hit(target, hitId, version, playheadNs) {
    const result = await invoke<HitDetail>('combat_hit', { target, hitId, version, ...(playheadNs && { playheadNs }) })
    if (!sameTarget(result.target, target) || result.version !== version || result.current.hitId !== hitId)
      throw 'stale'
    return result
  },
  async encounter(encounter, range = null, playheadNs) {
    const { target, version } = encounter
    const request = { target, version, encounter, range, limit: 512, ...(playheadNs && { playheadNs }) }
    let result: EncounterData | undefined
    let cursor: Cursor | null = null
    do {
      const page = await combatClient.query({ ...request, cursor })
      const key = page.encounter
      if (!key || !sameTarget(page.target, target) || page.version !== version ||
        !sameTarget(key.target, target) || key.version !== version ||
        key.firstTsNs !== encounter.firstTsNs || key.firstIngestOrder !== encounter.firstIngestOrder ||
        page.range?.startNs !== range?.startNs || page.range?.endNs !== range?.endNs ||
        (result && page.observedThroughNs !== result.observedThroughNs)) throw 'stale'
      if (!page.analysis) throw 'unavailable'
      if (!result) {
        if (!page.stats) throw 'unavailable'
        const { observedThroughNs, region, ended, completeness, synthetic, stats } = page
        result = {
          target, version, observedThroughNs, region, ended, completeness, synthetic,
          encounter, range, stats, playheadNs, ...page.analysis, points: [], effects: [],
        }
      }
      // Rows and points share the original order even when a hit was revised.
      const hits = new Map<string, HitDetail['current']>()
      for (const row of page.rows) {
        if (row.kind === 'effect') result.effects.push(row)
        if (row.kind === 'hit') hits.set(row.ingestOrder, row)
      }
      for (const point of page.analysis.points) {
        if (point.kind === 'skillCast') {
          result.points.push(point)
          continue
        }
        const hit = hits.get(point.ingestOrder)
        const direct = point.playerInstanceId && hit?.attackerInstanceId === point.playerInstanceId
        result.points.push({ ...point, directTargetInstanceId: direct ? hit.targetInstanceId : null })
      }
      cursor = page.nextCursor
    } while (cursor)
    return result
  },
}
