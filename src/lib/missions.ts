// Daily and weekly missions as the page shows them: as they stand now by the game's rules (src-tauri/src/rules.rs,
// `MissionList`), with their names.
import { t as text } from '@/lib/i18n'
import type { MissionEntry, MissionList } from '@/types'

export type Kind = 'daily' | 'weekly'

export interface MissionRow {
  key: number
  title: string
  description: string
  count: number
  /** The count it takes; null when the game data does not give it. */
  goal: number | null
  /** Reached its goal. */
  done: boolean
  /** Its reward was taken. */
  rewarded: boolean
  /** The membership it needs (its name), empty if none. */
  membership: string
  /** It needs a membership the account does not have now (false while not known). */
  locked: boolean
}

export interface MissionView {
  rows: MissionRow[]
  /** When they start over next (Unix seconds; 0: not known). */
  reset: number
  /** Started over since last heard: counts are the new period's (zero), not heard yet. */
  stale: boolean
  done: number
  rewarded: number
}

const DAY = 86400

/** `list` with the missions' names; `noMembership`: leave out the missions that need a membership. */
export function missionView(
  list: MissionList,
  names: Record<number, MissionEntry>,
  noMembership = false,
): MissionView {
  const rows = list.rows
    .map((m) => {
      const n = names[m.key]
      return {
        key: m.key,
        title: n?.title || text('progress.missionN', { n: m.key }),
        description: n?.description ?? '',
        count: m.count,
        goal: m.goal,
        done: m.done,
        rewarded: m.rewarded,
        membership: m.membership ? n?.membershipName || text('progress.member') : '',
        locked: m.locked,
      }
    })
    .filter((r) => !(noMembership && r.membership))
  return {
    rows,
    reset: list.reset,
    stale: list.stale,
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
