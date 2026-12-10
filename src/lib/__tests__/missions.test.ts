import { describe, expect, it } from 'vitest'
import { missionView, until } from '@/lib/missions'
import type { MissionList } from '@/types'

const names = {
  1: { title: 'A', description: 'A 3 次', goal: 3, membership: 0, membershipName: '', start: 0, end: 0 },
  2: { title: 'B', description: '', goal: 1, membership: 7, membershipName: '會員甲', start: 0, end: 0 },
}
// As the app works them out (src-tauri/src/rules.rs, where the rules are tested).
const list: MissionList = {
  rows: [
    { key: 1, count: 3, goal: 3, done: true, rewarded: false, membership: 0, locked: false },
    { key: 2, count: 1, goal: 1, done: true, rewarded: true, membership: 7, locked: true },
    { key: 9, count: 0, goal: 1, done: false, rewarded: false, membership: 0, locked: false },
  ],
  reset: 1000,
  stale: false,
}

describe('missionView', () => {
  it('names the missions, and counts what is done and taken', () => {
    const l = missionView(list, names)
    expect(l.rows.map((r) => [r.title, r.count, r.goal, r.done, r.rewarded, r.membership, r.locked])).toEqual([
      ['A', 3, 3, true, false, '', false],
      ['B', 1, 1, true, true, '會員甲', true],
      ['任務 9', 0, 1, false, false, '', false],
    ])
    expect([l.reset, l.stale, l.done, l.rewarded]).toEqual([1000, false, 2, 1])
  })

  it('keeps a goal the game data does not give as not known', () => {
    const l = missionView({ ...list, rows: [{ ...list.rows[2]!, goal: null, count: 4 }] }, names)
    expect(l.rows.map((r) => [r.count, r.goal, r.done])).toEqual([[4, null, false]])
  })

  it('leaves out those needing a membership when asked', () => {
    const l = missionView(list, names, true)
    expect(l.rows.map((r) => r.title)).toEqual(['A', '任務 9'])
    expect([l.done, l.rewarded]).toEqual([1, 0])
  })

  it('names a membership the game data does not name by its own word', () => {
    expect(missionView(list, { ...names, 2: { ...names[2], membershipName: '' } }).rows[1]!.membership).toBe('會員')
  })
})

it('until', () => {
  expect(until(100 + 2 * 86400 + 3 * 3600, 100)).toBe('2 天 3 小時')
  expect(until(100 + 3600 + 120, 100)).toBe('1 小時 2 分')
  expect(until(50, 100)).toBe('0 分')
})
