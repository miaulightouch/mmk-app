// What a character has left of the content with limited rewards: raids by group, the abyss season running now,
// black holes and summoning barriers. Counts are what was used of a limit, so a full bar means none is left.
import type { GameNames, Records } from '@/types'
import { t } from '@/lib/i18n'

type Names = Pick<
  GameNames,
  | 'raidGroups'
  | 'raids'
  | 'abyssSeasons'
  | 'abyssGroups'
  | 'abyssDungeons'
  | 'abyssSchedules'
  | 'abyssDifficulties'
  | 'summonCircleMaxRewards'
>

export type RaidRow = {
  key: number
  name: string
  /** Rewards taken this schedule, from all its difficulties. */
  taken: number
  /** Rewards it gives this schedule: its own and the extra ones. */
  max: number
  /** Its boss thumbnail (icon name; empty: none). */
  icon: string
}

/** The raid groups the character has a record of (others are not open to it, or not in the game yet). */
export function raidRows(r: Records, names: Pick<Names, 'raidGroups' | 'raids'>): RaidRow[] {
  return r.raidGroups
    .filter((g) => names.raidGroups[g.key])
    .map((g) => {
      const info = names.raidGroups[g.key]!
      const taken = r.raids.filter((x) => names.raids[x.key]?.group === g.key).reduce((n, x) => n + x.rewardsTaken, 0)
      return { key: g.key, name: info.name, taken, max: info.maxRewards + g.extraRewards, icon: info.icon ?? '' }
    })
    .sort((a, b) => a.name.localeCompare(b.name))
}

export type AbyssGroupRow = {
  key: number
  name: string
  /** Cleared since the season's weekly cycle began. */
  clearedThisWeek: boolean
  /** Highest tier ever cleared, party or solo (null: none). */
  bestTier: number | null
  /** That tier as the game shows it: its name and color. */
  best: { name: string; color: string } | null
  /** Its boss thumbnail (icon name; empty: none). */
  icon: string
}

export type AbyssWeek = {
  season: number
  name: string
  /** Cycle rewards taken and the most there are this week. */
  taken: number
  max: number
  groups: AbyssGroupRow[]
}

/** The abyss season running at `now` (Unix seconds), with the character's record of it. */
export function abyssWeek(r: Records, names: Names, now: number): AbyssWeek | null {
  const s = names.abyssSchedules.find((x) => x.start <= now && now < x.end)
  if (!s) return null
  const season = r.abyssSeasons.find((x) => x.key === s.season)
  const groups = s.groups.map((g) => {
    let best: number | null = null
    let week = false
    for (const d of r.abyssDungeons) {
      const info = names.abyssDungeons[d.key]
      if (info?.group !== g) continue
      if (d.clears > 0 && (best == null || info.tier > best)) best = info.tier
      if (d.cycleClears > 0) week = true
    }
    const d = best != null ? names.abyssDifficulties[best] : undefined
    return {
      key: g,
      name: names.abyssGroups[g]?.name ?? t('深淵 {g}', { g }),
      clearedThisWeek: week,
      bestTier: best,
      best: best == null ? null : d ? { name: d.name, color: d.color } : { name: t('{best} 階', { best }), color: '' },
      icon: names.abyssGroups[g]?.icon ?? '',
    }
  })
  return {
    season: s.season,
    name: names.abyssSeasons[s.season] ?? t('深淵'),
    taken: season?.rewardsTaken ?? 0,
    max: s.maxWeeklyRewards,
    groups,
  }
}

export type Limit = { used: number; max: number }

/**
 * Black hole entries (shared by every black hole) as used of today's and the whole: the game tells what is
 * left, and how many were entered today and this week. The limit is taken as left plus entered (INFERRED: it
 * matched the game while none were entered).
 */
export function blackHoles(r: Records): { today: Limit; total: Limit } | null {
  const d = r.dimension
  if (!d) return null
  return {
    today: { used: d.daily, max: d.availableToday + d.daily },
    total: { used: d.weekly, max: d.availableTotal + d.weekly },
  }
}

/** Summoning barrier rewards taken of those the character can hold. */
export function summonBarrier(r: Records, names: Pick<Names, 'summonCircleMaxRewards'>): Limit | null {
  const left = r.summonCircleRewards
  if (left == null) return null
  const max = Math.max(names.summonCircleMaxRewards, left)
  return { used: max - left, max }
}
