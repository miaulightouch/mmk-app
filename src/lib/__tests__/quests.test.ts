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

  it('tells no distance on a quest: only a part-time job has one', () => {
    const log = questLog([quest({ instance: 1 }), quest({ instance: 2, status: 'open' }), quest({ instance: 3, status: 'done' })])!
    expect(log.flatMap((g) => g.rows.map((r) => r.far))).toEqual(['', '', ''])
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
    const spots = {
      A: { zone: 9, x: 0, y: 0, gate: false },
      C: { zone: 7, x: 50.23, y: 143.74, gate: false },
      D: { zone: 7, x: 70, y: 100, gate: false },
    }
    const g = arbeitLog(board(rows), spots, { zone: 7, x: 69.83, y: 92.68 })
    const order = g.flatMap((x) => x.rows.map((r) => r.quest))
    expect(order).toEqual([4, 3, 1, 2])
    expect(g[0]!.rows[1]!.far).toBe('約 50m')
    expect(g[0]!.rows[1]!.sub).not.toMatch(/\dm/)
    expect(g[0]!.rows[2]!.far).toBe('')
  })

  // The board's readings of 12-10 (TW), in made-up zones and coordinates: each zone's places are moved together by
  // a fixed offset, so every distance between them is the one measured. Where we stood, the places and the moon gates,
  // and the metres the job board showed. The three readings of 12-09 are not here: we stood in a zone with no moon
  // gate known, so the first part of the way is not known (they fit the rule only as a shared unknown first leg).
  const TOWN = 2
  const VILLAGE = 1
  const gate = (zone: number, x: number, y: number) => ({ zone, x, y, gate: true })
  const places = {
    Miller: { zone: VILLAGE, x: 322.63, y: -241.42, gate: false },
    Teacher: { zone: VILLAGE, x: 233.77, y: -216.44, gate: false },
    // Where a weekday job is done (a dungeon's entrance): no job is counted to it by the app, but the board's reading
    // checks the rule.
    Entrance: { zone: VILLAGE, x: 394.858, y: -100.792, gate: false },
    TownGateN: gate(TOWN, -577.424, 502.025),
    TownGateW: gate(TOWN, -689.44, 275.812),
    TownGateS: gate(TOWN, -350.824, 213.725),
    VillageGateN: gate(VILLAGE, 367.09, -115.14),
    VillageGateE: gate(VILLAGE, 383.12, -326.1),
    VillageGateS: gate(VILLAGE, 298.18, -295.45),
  }
  const door = { zone: TOWN, x: -495.12, y: 398.97 }
  const pier = { zone: VILLAGE, x: 264.02, y: -244.61 }
  const shown = async (at: { zone: number; x: number; y: number }, spot: string) => {
    const { arbeitLog } = await import('@/lib/quests')
    return arbeitLog(board([row(1, '', spot)]), places, at)[0]!.rows[0]!.far
  }
  it('counts across zones as the board does: to our nearest moon gate, then from the gate nearest the place', async () => {
    // In the town by a house door: the miller's job (in the village) 190 m, the job at the entrance 160 m.
    expect(await shown(door, 'Miller')).toBe('約 190m')
    expect(await shown(door, 'Entrance')).toBe('約 160m')
  })
  it('counts in the same zone the shorter of straight and through the moon gates', async () => {
    // In the village by the pier: the miller's job 55 m and the teacher herself 40 m (straight is shorter); the job at
    // the entrance 90 m (through the gates: straight there is 194 m).
    expect(await shown(pier, 'Miller')).toBe('約 55m')
    expect(await shown(pier, 'Teacher')).toBe('約 40m')
    expect(await shown(pier, 'Entrance')).toBe('約 90m')
  })
  it('tells no distance from a zone with no known moon gate', async () => {
    expect(await shown({ zone: 3, x: 0, y: 0 }, 'Miller')).toBe('')
  })
})
