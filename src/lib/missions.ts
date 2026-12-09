// Daily and weekly missions as they stand now: past their reset time the game has started them over, whatever was
// last heard.
import { t as text } from '@/lib/i18n'
import type { CharacterProgress, MembershipState, MissionInfo, MissionState } from '@/types'

export type Kind = 'daily' | 'weekly'

export interface MissionRow {
  key: number
  title: string
  description: string
  count: number
  goal: number
  /** Reached its goal. */
  done: boolean
  /** Its reward was taken. */
  rewarded: boolean
  /** The membership it needs (its name), empty if none. */
  membership: string
  /** It needs a membership the account does not have now (false while not known). */
  locked: boolean
}

export interface MissionList {
  rows: MissionRow[]
  /** When they start over next (Unix seconds; 0: not known). */
  reset: number
  /** Started over since last heard: counts are the new period's (zero), not heard yet. */
  stale: boolean
  done: number
  rewarded: number
}

const DAY = 86400

/** The account's memberships as last told by any of its characters (they are the account's), or null if none has
 * told them. */
export function accountMemberships(chars: CharacterProgress[]): MembershipState[] | null {
  const told = chars.map((c) => c.records).filter((r) => r != null)
  if (!told.length) return null
  return told.reduce((a, b) => (b.updated > a.updated ? b : a)).memberships
}

export interface ListOptions {
  /** Leave out the missions that need a membership. */
  noMembership?: boolean
  /** The account's memberships (null: not known). */
  memberships?: MembershipState[] | null
}

/** The list of `kind` for `c` as it stands at `now` (Unix seconds). */
export function missionList(
  c: CharacterProgress,
  kind: Kind,
  names: Record<number, MissionInfo>,
  now: number,
  { noMembership = false, memberships = null }: ListOptions = {},
): MissionList {
  const has = (key: number) => !memberships || memberships.some((m) => m.key === key && m.expire > now)
  const list: MissionState[] = kind === 'daily' ? c.daily : c.weekly
  const told = kind === 'daily' ? c.dailyReset : c.weeklyReset
  const stale = told > 0 && now >= told
  // The next one after `now`: resets come a day (a week) apart.
  const period = kind === 'daily' ? DAY : 7 * DAY
  const reset = told > 0 && stale ? told + Math.ceil((now - told + 1) / period) * period : told
  // A mission not open now (one taking another's place) the game does not show, though the server tells of it.
  const open = (k: number) => {
    const n = names[k]
    return !n || ((!n.start || n.start <= now) && (!n.end || now < n.end))
  }
  const rows = list
    .filter((m) => open(m.key))
    .map((m) => {
      const n = names[m.key]
      const goal = Math.max(n?.goal ?? 1, 1)
      const count = stale ? 0 : Math.min(m.count, goal)
      const rewarded = !stale && m.rewarded
      return {
        key: m.key,
        title: n?.title || text('progress.missionN', { n: m.key }),
        description: n?.description ?? '',
        count,
        goal,
        done: count >= goal,
        rewarded,
        membership: n?.membership ? n.membershipName || text('progress.member') : '',
        locked: !!n?.membership && !has(n.membership),
      }
    })
    .filter((r) => !(noMembership && r.membership))
  return {
    rows,
    reset,
    stale,
    done: rows.filter((r) => r.done).length,
    rewarded: rows.filter((r) => r.rewarded).length,
  }
}

/** "6 小時 20 分" until `at` from `now`. */
export function until(at: number, now: number): string {
  const s = Math.max(0, at - now)
  const d = Math.floor(s / DAY)
  const h = Math.floor((s % DAY) / 3600)
  const m = Math.floor((s % 3600) / 60)
  if (d) return text('progress.daysHours', { d, h })
  if (h) return text('progress.hoursMinutes', { h, m })
  return text('progress.minutes', { m })
}
