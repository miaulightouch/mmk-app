import { describe, expect, it } from 'vitest'
import { abyssWeek, blackHoles, raidRows, summonBarrier } from '@/lib/records'
import type { Records } from '@/types'

const records = (r: Partial<Records>): Records => ({
  updated: 0,
  abyssSeasons: [],
  abyssDungeons: [],
  raidGroups: [],
  raids: [],
  dimension: null,
  memberships: [],
  summonCircleRewards: null,
  arbeit: null,
  barter: null,
  inventory: null,
  altering: null,
  quests: null,
  ...r,
})

const names = {
  raidGroups: {
    1: { name: '甲', maxRewards: 1, icon: '' },
    2: { name: '乙', maxRewards: 1, icon: '' },
    3: { name: '丙', maxRewards: 1, icon: '' },
  },
  raids: {
    11: { group: 1, difficulty: '難度甲' },
    12: { group: 1, difficulty: '難度乙' },
    21: { group: 2, difficulty: '難度乙' },
  },
  abyssSeasons: { 100: '舊賽季', 200: '新賽季' },
  abyssGroups: { 7: { name: '洞', season: 200, icon: 'cave' }, 8: { name: '殿', season: 200, icon: '' } },
  abyssDifficulties: { 2: { name: '難度甲', color: '#336699' }, 3: { name: '難度乙', color: '#cc9933' } },
  abyssDungeons: {
    71: { group: 7, tier: 2, solo: true },
    72: { group: 7, tier: 3, solo: false },
    81: { group: 8, tier: 2, solo: false },
  },
  abyssSchedules: [
    { season: 100, start: 0, end: 1000, groups: [5], maxWeeklyRewards: 3 },
    { season: 200, start: 1000, end: 2000, groups: [7, 8], maxWeeklyRewards: 3 },
  ],
  summonCircleMaxRewards: 7,
  raidSchedules: [],
}

describe('raidRows', () => {
  it('counts rewards over a group’s difficulties, with its extra ones, for groups the character has', () => {
    const r = records({
      raidGroups: [
        { key: 1, extraRewards: 1, extraRewardIncrements: 0 },
        { key: 2, extraRewards: 0, extraRewardIncrements: 0 },
      ],
      raids: [
        { key: 11, clears: 4, rewardsTaken: 1 },
        { key: 12, clears: 2, rewardsTaken: 1 },
        { key: 21, clears: 1, rewardsTaken: 0 },
      ],
    })
    expect(raidRows(r, names, 0)).toEqual([
      { key: 2, name: '乙', taken: 0, max: 1, icon: '' },
      { key: 1, name: '甲', taken: 2, max: 2, icon: '' },
    ])
  })

  it('leaves out a group the rotation running now does not open', () => {
    const r = records({
      raidGroups: [
        { key: 1, extraRewards: 0, extraRewardIncrements: 0 },
        { key: 2, extraRewards: 0, extraRewardIncrements: 0 },
      ],
    })
    const raidSchedules = [
      { start: 100, end: 200, groups: [1, 2] },
      { start: 200, end: 300, groups: [2] },
    ]
    const keys = (now: number) => raidRows(r, { ...names, raidSchedules }, now).map((x) => x.key)
    expect(keys(150)).toEqual([2, 1])
    expect(keys(250)).toEqual([2])
    // No rotation known for the time: every group with a record.
    expect(keys(400)).toEqual([2, 1])
  })
})

describe('abyssWeek', () => {
  it('takes the season running now, its groups cleared this week, best tiers and boss thumbnails', () => {
    const r = records({
      abyssSeasons: [{ key: 200, cycleStart: 1000, rewardsTaken: 1 }],
      abyssDungeons: [
        { key: 71, clears: 30, cycleClears: 0, cycleEntered: 0 },
        { key: 72, clears: 1, cycleClears: 1, cycleEntered: 1100 },
      ],
    })
    expect(abyssWeek(r, names, 1500)).toEqual({
      season: 200,
      name: '新賽季',
      taken: 1,
      max: 3,
      groups: [
        {
          key: 7,
          name: '洞',
          clearedThisWeek: true,
          bestTier: 3,
          best: { name: '難度乙', color: '#cc9933' },
          week: { name: '難度乙', color: '#cc9933' },
          icon: 'cave',
        },
        { key: 8, name: '殿', clearedThisWeek: false, bestTier: null, best: null, week: null, icon: '' },
      ],
    })
    expect(abyssWeek(r, names, 3000)).toBeNull()
    // Past the weekly reset: the best stays, nothing of this week does.
    const stale = abyssWeek(r, names, 1500, true)!
    expect(stale.taken).toBe(0)
    expect(stale.groups[0]).toMatchObject({
      clearedThisWeek: false,
      week: null,
      best: { name: '難度乙', color: '#cc9933' },
    })
  })
})

describe('limits', () => {
  it('reads black holes as used of left plus entered', () => {
    const r = records({ dimension: { availableToday: 6, availableTotal: 12, daily: 2, weekly: 2 } })
    expect(blackHoles(r)).toEqual({ today: { used: 2, max: 8 }, total: { used: 2, max: 14 } })
    expect(blackHoles(records({}))).toBeNull()
    expect(blackHoles(r, { daily: true })).toEqual({ today: { used: 0, max: 8 }, total: { used: 2, max: 14 } })
  })
  it('reads summoning barrier rewards as taken of the most', () => {
    expect(summonBarrier(records({ summonCircleRewards: 5 }), names)).toEqual({ used: 2, max: 7 })
    expect(summonBarrier(records({}), names)).toBeNull()
  })
})
