import { describe, expect, it } from 'vitest'
import { questLog, questProgress } from '@/lib/quests'
import type { ArbeitBoard, ArbeitRow, QuestRow } from '@/types'

// Quests as the app works them out (src-tauri/src/rules.rs, where the rules are tested).
const quest = (q: Partial<QuestRow>): QuestRow => ({
  quest: 1,
  instance: 1,
  kind: 'side',
  status: 'accepted',
  phase: 'accepted',
  title: [{ text: '標題' }],
  description: [],
  npc: '',
  stepTitle: [],
  objectives: [],
  icon: '',
  deadline: 0,
  expired: false,
  repeatable: false,
  rewarded: false,
  filter: 'guide',
  ...q,
})

describe('questLog', () => {
  it('lists those in progress first, the main story first among them', () => {
    const log = questLog([
      quest({ instance: 1, status: 'done' }),
      quest({ instance: 2, kind: 'side' }),
      quest({ instance: 3, kind: 'main', filter: null }),
      quest({ instance: 4, status: 'open' }),
    ])!
    expect(log.map((g) => g.key)).toEqual(['accepted', 'open', 'done'])
    expect(log[0]!.rows.map((r) => r.instance)).toEqual([3, 2])
  })

  it('knows none told, and an empty log', () => {
    expect(questLog(null)).toBeNull()
    expect(questLog([])).toEqual([])
  })

  it('shows a marker the app could not fill in as the word for one', () => {
    const [g] = questLog([
      quest({
        title: [{ text: '找' }, { unknown: 'item' }],
        npc: '鄧肯',
        stepTitle: [{ text: '第一步' }],
      }),
    ])!
    expect(g!.rows[0]!.title).toBe('找（不明）')
    expect(g!.rows[0]!.sub).toBe('鄧肯・第一步')
  })

  it('keeps to one filter, or to those not accepted yet', () => {
    const all = [quest({ instance: 1 }), quest({ instance: 2, filter: 'epic' }), quest({ instance: 3, status: 'open' })]
    const ids = (f: Parameters<typeof questLog>[1]) => questLog(all, f)!.flatMap((g) => g.rows.map((r) => r.instance))
    expect(ids('epic')).toEqual([2])
    expect(ids('open')).toEqual([3])
  })

  it('counts the progress of its objectives', () => {
    const [g] = questLog([
      quest({
        expired: true,
        objectives: [
          { text: [{ text: '甲' }], count: 5, goal: 5, done: true },
          { text: [{ text: '乙' }], count: 0, goal: 5, done: false },
          { text: [{ text: '丙' }], count: 3, goal: 0, done: false },
        ],
      }),
    ])!
    const r = g!.rows[0]!
    expect(r.expired).toBe(true)
    expect(r.objectives.map((o) => [o.text, o.done])).toEqual([
      ['甲', true],
      ['乙', false],
      ['丙', false],
    ])
    expect(questProgress(r)).toBe(0.5)
  })
})

describe('arbeitLog by distance', () => {
  const row = (quest: number, place: string, spot: string): ArbeitRow => ({
    quest,
    title: [{ text: `t${quest}` }],
    npc: '',
    npcIcon: '',
    place,
    spot,
    reward: '',
    kind: 'basic',
    difficulty: 'easy',
    status: 'open',
    rewarded: false,
    deadline: 0,
    expired: false,
  })
  const board = (rows: ArbeitRow[]): ArbeitBoard => ({ rows, done: 0, next: 0, stale: false })
  it('puts the nearest in the zone first, then the rest in board order, whatever their text says; the distance is floored to 5 m', async () => {
    const { arbeitLog } = await import('@/lib/quests')
    const rows = [row(1, '庫漢旅館', 'A'), row(2, '杜巴頓銀行', 'Nowhere'), row(3, '杜巴頓鐵匠鋪', 'C'), row(4, '杜巴頓學校', 'D')]
    const spots = { A: { zone: 9, x: 0, y: 0 }, C: { zone: 7, x: -49.77, y: 43.74 }, D: { zone: 7, x: -30, y: 0 } }
    const g = arbeitLog(board(rows), spots, { zone: 7, x: -30.17, y: -7.32 })
    const order = g.flatMap((x) => x.rows.map((r) => r.quest))
    expect(order).toEqual([4, 3, 1, 2])
    expect(g[0]!.rows[1]!.sub).toContain('50m')
    expect(g[0]!.rows[2]!.sub).not.toMatch(/\dm/)
  })
})
