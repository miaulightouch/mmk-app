import { describe, expect, it } from 'vitest'
import { missionList, until } from '@/lib/missions'
import type { CharacterProgress } from '@/types'

const names = {
  1: { title: 'A', description: 'A 3 次', goal: 3, membership: 0, membershipName: '', start: 0, end: 0 },
  2: { title: 'B', description: '', goal: 1, membership: 7, membershipName: '會員甲', start: 0, end: 0 },
}
const char = (reset: number): CharacterProgress => ({
  id: '1',
  name: 'x',
  updated: 0,
  daily: [
    { key: 1, count: 5, rewarded: false },
    { key: 2, count: 1, rewarded: true },
    { key: 9, count: 0, rewarded: false },
  ],
  weekly: [],
  dailyMilestones: [],
  weeklyMilestones: [],
  dailyReset: reset,
  weeklyReset: 0,
  records: null,
})

describe('missionList', () => {
  it('shows counts up to the goal, and what is done and taken', () => {
    const l = missionList(char(1000), 'daily', names, 500)
    expect(l.stale).toBe(false)
    expect(l.reset).toBe(1000)
    expect(l.rows.map((r) => [r.title, r.count, r.goal, r.done, r.rewarded])).toEqual([
      ['A', 3, 3, true, false],
      ['B', 1, 1, true, true],
      ['任務 9', 0, 1, false, false],
    ])
    expect([l.done, l.rewarded]).toEqual([2, 1])
  })

  it('leaves out a mission not open now (one that took or will take the place of another)', () => {
    const swapped = {
      ...names,
      3: { title: 'C', description: '', goal: 2, membership: 0, membershipName: '', start: 0, end: 400 },
      4: { title: 'C', description: '', goal: 1, membership: 0, membershipName: '', start: 400, end: 0 },
    }
    const c = {
      ...char(1000),
      daily: [
        { key: 3, count: 2, rewarded: false },
        { key: 4, count: 1, rewarded: true },
      ],
    }
    expect(missionList(c, 'daily', swapped, 500).rows.map((r) => [r.key, r.goal])).toEqual([[4, 1]])
    expect(missionList(c, 'daily', swapped, 300).rows.map((r) => [r.key, r.goal])).toEqual([[3, 2]])
  })

  it('marks those needing a membership the account has not', () => {
    const member = (expire: number) => ({ memberships: [{ key: 7, start: 0, expire }] })
    const locked = (o: object) => missionList(char(1000), 'daily', names, 500, o).rows.map((r) => r.locked)
    expect(locked({})).toEqual([false, false, false])
    expect(locked({ memberships: [] })).toEqual([false, true, false])
    expect(locked(member(600))).toEqual([false, false, false])
    expect(locked(member(400))).toEqual([false, true, false])
    expect(missionList(char(1000), 'daily', names, 500).rows[1]!.membership).toBe('會員甲')
  })

  it('leaves out those needing a membership when asked', () => {
    const l = missionList(char(1000), 'daily', names, 500, { noMembership: true })
    expect(l.rows.map((r) => r.title)).toEqual(['A', '任務 9'])
    expect([l.done, l.rewarded]).toEqual([1, 0])
  })

  it('starts over past its reset, and says when the next one is', () => {
    const l = missionList(char(1000), 'daily', names, 1000 + 86400 + 5)
    expect(l.stale).toBe(true)
    expect(l.reset).toBe(1000 + 2 * 86400)
    expect(l.rows.every((r) => r.count === 0 && !r.rewarded)).toBe(true)
  })
})

it('until', () => {
  expect(until(100 + 2 * 86400 + 3 * 3600, 100)).toBe('2 天 3 小時')
  expect(until(100 + 3600 + 120, 100)).toBe('1 小時 2 分')
  expect(until(50, 100)).toBe('0 分')
})
