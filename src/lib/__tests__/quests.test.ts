import { describe, expect, it } from 'vitest'
import { questLog, questProgress, questText } from '@/lib/quests'
import type { QuestState, Records } from '@/types'

const quest = (q: Partial<QuestState>): QuestState => ({
  instance: 1,
  quest: 1,
  kind: 'side',
  name: 'Side_Test',
  title: '標題',
  description: '',
  npc: '',
  status: 'accepted',
  accepted: 0,
  deadline: 0,
  rewarded: false,
  step: 0,
  stepTitle: '',
  objectives: [],
  repeatable: false,
  npcIcon: '',
  ...q,
})
const records = (quests: QuestState[] | null) => ({ quests }) as Records

describe('questText', () => {
  it("fills in an NPC's name and takes the markup out", () => {
    const npcs = { Duncan_Male: '鄧肯' }
    expect(questText('向%npc,Duncan%說話', npcs)).toBe('向鄧肯說話')
    expect(questText('在$world,Tir$找<color=#fff>%item,X%</color>', npcs)).toBe('在…找…')
    const words = { 'world,Tir': '堤爾', 'fakeitem,Q_Gem': '小珠子' }
    expect(questText('在$world, Tir$找%fakeitem,Sub_X,Q_Gem%與%world,Nowhere%', npcs, words)).toBe('在堤爾找小珠子與…')
    expect(questText('在%甲%與%乙%使用')).toBe('在甲與乙使用')
    expect(questText('收集%item,Rune_X%', {}, { 'item,Rune_X': '符文：%RuneTier, Season01, 8% 碎片' })).toBe(
      '收集符文：★8 碎片',
    )
    expect(questText('是%RuneTier,Season01,8%符文')).toBe('是★8符文')
    expect(questText('<custom=a/>一\\n二')).toBe('一\n二')
  })
})

describe('questLog', () => {
  it('lists those in progress first, the main story first among them', () => {
    const log = questLog(
      records([
        quest({ instance: 1, status: 'done' }),
        quest({ instance: 2, kind: 'side' }),
        quest({ instance: 3, kind: 'main' }),
        quest({ instance: 4, status: 'open', step: -1 }),
      ]),
      { npcs: {}, questWords: {}, questCategories: {} },
      0,
    )!
    expect(log.map((g) => g.key)).toEqual(['accepted', 'open', 'done'])
    expect(log[0]!.rows.map((r) => r.instance)).toEqual([3, 2])
  })

  it('knows none told, and an empty log', () => {
    expect(questLog(records(null), { npcs: {}, questWords: {}, questCategories: {} }, 0)).toBeNull()
    expect(questLog(records([]), { npcs: {}, questWords: {}, questCategories: {} }, 0)).toEqual([])
  })

  it('marks one past its deadline, and counts the progress of its objectives', () => {
    const [g] = questLog(
      records([
        quest({
          deadline: 100,
          objectives: [
            { text: '甲', count: 5, goal: 5 },
            { text: '乙', count: 0, goal: 5 },
            { text: '丙', count: 3, goal: 0 },
          ],
        }),
      ]),
      { npcs: {}, questWords: {}, questCategories: {} },
      200,
    )!
    const r = g!.rows[0]!
    expect(r.expired).toBe(true)
    expect(r.objectives.map((o) => o.done)).toEqual([true, false, false])
    expect(questProgress(r)).toBe(0.5)
  })
})

describe('inTown', () => {
  it('matches a place to the zone by the town its text starts with', async () => {
    const { inTown } = await import('@/lib/quests')
    expect(inTown('堤爾克那食品店', '堤爾克那')).toBe(true)
    expect(inTown('庫漢旅館', '庫漢')).toBe(true)
    expect(inTown('杜巴頓銀行', '堤爾克那')).toBe(false)
    expect(inTown('杜巴頓銀行', '')).toBe(false)
  })
})

describe('arbeitLog by distance', () => {
  const row = (quest: number, place: string, spot: { zone: number; x: number; y: number } | null) => ({
    quest,
    title: `t${quest}`,
    npc: '',
    npcIcon: '',
    place,
    spot,
    reward: '',
    kind: 'basic' as const,
    difficulty: 'easy' as const,
    status: 'open' as const,
    rewarded: false,
    deadline: 0,
  })
  const board = (rows: ReturnType<typeof row>[]) => ({ rows, done: 0, next: 0, stale: false })
  it('puts the nearest in the zone first, then the town by name, then the rest; the distance is floored to 5 m', async () => {
    const { arbeitLog } = await import('@/lib/quests')
    const rows = [
      row(1, '庫漢旅館', { zone: 9, x: 0, y: 0 }),
      row(2, '杜巴頓銀行', null),
      row(3, '杜巴頓鐵匠鋪', { zone: 7, x: -49.77, y: 43.74 }),
      row(4, '杜巴頓學校', { zone: 7, x: -30, y: 0 }),
    ]
    const g = arbeitLog(board(rows), 0, '杜巴頓', { zone: 7, x: -30.17, y: -7.32 })
    const order = g.flatMap((x) => x.rows.map((r) => r.quest))
    expect(order).toEqual([4, 3, 2, 1])
    expect(g[0]!.rows[1]!.sub).toContain('50m')
    expect(g[0]!.rows[2]!.sub).not.toMatch(/\dm/)
  })
})
