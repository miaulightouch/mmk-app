import type { PersonalProgress, PersonalProgress_Entry as Entry } from '../proto/gen/mmk_pb'

const day = 86400000n
const periods = {
  daily: { reset: 'dailyReset', span: day },
  weekly: { reset: 'accountReset', span: 7n * day },
} as const

type Period = keyof typeof periods
type Cycle = {
  state: 'full' | 'unknown' | 'expired' | 'waiting' | 'partial'
  // Only deadlines trusted at receipt can confirm subsequent rows.
  deadline?: bigint
  // A contradictory update discards continuity, but cannot move time back.
  floor?: bigint
  pendingMissions?: Entry[]
}
export type MissionCycles = Record<Period, Cycle>

function baseline(now: bigint, at: bigint | undefined, span: bigint): Cycle {
  if (at === undefined || at < 946684800000n || at >= 4102444800000n || at > now + span)
    return { state: 'unknown' }
  return at <= now ? { state: 'expired' } : { state: 'full', deadline: at }
}

export function missionSnapshot(now: bigint, progress: PersonalProgress): MissionCycles {
  return {
    daily: baseline(now, progress.dailyReset, periods.daily.span),
    weekly: baseline(now, progress.accountReset, periods.weekly.span),
  }
}

// Counts and claims replace the complete row. Keep its original display order.
function merge(rows: Entry[], changes: Entry[]) {
  if (!changes.length) return rows
  const byKey = new Map(rows.map(row => [row.key, row]))
  for (const row of changes) byKey.set(row.key, row)
  return [...byKey.values()]
}

function advance(cycle: Cycle, current: Entry[], now: bigint, at: bigint | undefined, rows: Entry[], span: bigint): {
  cycle: Cycle, rows: Entry[], replace: boolean
} {
  const old = cycle.deadline
  const floor = old ?? cycle.floor
  const expired = old !== undefined && now >= old
  if (at === undefined && expired) {
    // A row captured exactly at the old deadline has ambiguous ownership.
    const pendingMissions = now > old && now < old + span
      ? merge(cycle.pendingMissions ?? [], rows) : []
    return { cycle: { state: 'expired', deadline: old, pendingMissions }, rows: [], replace: true }
  }
  if (at !== undefined && (at !== old || expired)) {
    const incoming = baseline(now, at, span)
    if (incoming.deadline !== undefined && (floor === undefined || at >= floor)) {
      // Never predict the next reset or promote rows across a gap.
      const pending = expired && at === old + span ? cycle.pendingMissions : undefined
      const confirmed = merge(pending ?? [], rows)
      return { cycle: { state: confirmed.length ? 'partial' : 'waiting', deadline: at },
        rows: confirmed, replace: true }
    }
    if (floor !== undefined || incoming.state === 'expired' || cycle.state === 'expired') {
      const state = incoming.state === 'expired' ? 'expired' : 'unknown'
      return { cycle: { state, floor }, rows: [], replace: true }
    }
  }
  if (cycle.state === 'expired' || cycle.floor !== undefined) return { cycle, rows: [], replace: false }
  // With no evidence of a deadline retain observations as undated, never as a new cycle.
  const next = cycle.state === 'waiting' && rows.length ? { ...cycle, state: 'partial' as const } : cycle
  return { cycle: next, rows: merge(current, rows), replace: false }
}

export function updateMissions(
  current: PersonalProgress, cycles: MissionCycles, now: bigint, change: PersonalProgress, updated: Set<string>,
) {
  const progress = { ...current }
  const next = { ...cycles }
  for (const period of ['daily', 'weekly'] as const) {
    const { reset, span } = periods[period]
    const result = advance(cycles[period], current[period], now, change[reset], change[period], span)
    next[period] = result.cycle
    progress[period] = result.rows
    progress[reset] = change[reset] ?? current[reset]
    const prefix = period + '/'
    if (result.replace) {
      for (const id of updated) if (id.startsWith(prefix)) updated.delete(id)
    }
    if (result.rows.length) {
      for (const row of result.replace ? result.rows : change[period]) updated.add(prefix + row.key)
    }
  }
  return { progress, cycles: next }
}
