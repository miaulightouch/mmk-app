import { describe, expect, it } from 'vitest'
import { sampleCharacter } from '@/dev/character'
import {
  LEFT,
  RIGHT,
  activeQuest,
  column,
  heldItems,
  known,
  loadShare,
  loadText,
  movedQuest,
  seenMoneys,
  others,
  questCounts,
  questLine,
  wallet,
} from '@/lib/character'
import type { Character, QuestState } from '@/types'

describe('character page', () => {
  it('lays the gear out in its two columns, a slot with nothing worn left empty', () => {
    const c = sampleCharacter()
    c.equipment = c.equipment.filter((g) => g.slot !== 'emblem')
    const l = column(c, LEFT)
    expect(l.map((x) => x.slot)).toEqual(['weapon', 'head', 'top', 'bottom', 'gloves'])
    expect(l[0]!.gear?.enhance).toBe(9)
    const r = column(c, RIGHT)
    expect(r.find((x) => x.slot === 'emblem')!.gear).toBeNull()
    expect(others(c)).toEqual([])
    c.equipment.push({ ...c.equipment[0]!, slot: 'other', key: 1 })
    expect(others(c).map((g) => g.key)).toEqual([1])
  })

  it('says how much is carried, what is not known as ?', () => {
    expect(loadText({ weight: 869.7, capacity: 1230 })).toBe(`869.7 / ${(1230).toLocaleString()}`)
    expect(loadText({ weight: null, capacity: 2000 })).toBe(`? / ${(2000).toLocaleString()}`)
    expect(loadText({ weight: null, capacity: null })).toBeNull()
    expect(loadText(null)).toBeNull()
    expect(loadShare({ weight: 615, capacity: 1230 })).toBe(0.5)
    expect(loadShare({ weight: 2000, capacity: 1230 })).toBe(1)
    expect(loadShare({ weight: null, capacity: 1230 })).toBeNull()
    expect(loadShare({ weight: 1, capacity: 0 })).toBeNull()
  })

  it('knows nothing until something is told', () => {
    const none: Character = {
      name: null,
      job: null,
      level: null,
      combatScore: null,
      zone: 3,
      activity: 'unknown',
      bag: null,
      accountStorage: null,
      characterStorage: null,
      equipment: [],
      equipmentKnown: false,
    }
    expect(known(null)).toBe(false)
    expect(known(none)).toBe(false)
    expect(known({ ...none, activity: 'idle' })).toBe(true)
    expect(known(sampleCharacter())).toBe(true)
  })
})

const quest = (
  instance: number,
  kind: QuestState['kind'],
  counts: [number, number][],
  more: Partial<QuestState> = {},
): QuestState => ({
  instance,
  quest: instance,
  kind,
  name: `Q${instance}`,
  title: `任務 ${instance}`,
  description: '',
  npc: '',
  npcIcon: '',
  status: 'accepted',
  accepted: 0,
  deadline: 0,
  rewarded: false,
  step: 0,
  stepTitle: '',
  objectives: counts.map(([count, goal], i) => ({ text: `目標 ${i}`, count, goal })),
  repeatable: false,
  ...more,
})

describe('what it carries', () => {
  const inv = {
    items: [
      { key: 1, bag: 2, accountStorage: 0, characterStorage: 5 },
      { key: 2, bag: 9, accountStorage: 1, characterStorage: 0 },
    ],
    wallet: [{ money: 16, amount: 300 }],
  }
  it('lists what is in a place, most first, named where known', () => {
    const items = { 2: { name: '乙', icon: 'item_b', rune: false, rarity: 'epic' as const } }
    expect(heldItems(inv, 'bag', items).map((x) => [x.key, x.count, x.name])).toEqual([
      [2, 9, '乙'],
      [1, 2, ''],
    ])
    expect(heldItems(inv, 'characterStorage', items).map((x) => x.key)).toEqual([1])
    expect(heldItems(null, 'bag', items)).toEqual([])
  })
  it('lists the moneys any wallet was seen to hold', () => {
    expect(
      seenMoneys([
        { records: { inventory: inv } },
        { records: null },
        { records: { inventory: { items: [], wallet: [{ money: 3, amount: 1 }] } } },
      ]),
    ).toEqual([3, 16])
  })
  it('names the wallet', () => {
    expect(wallet(inv, { 16: { name: '代幣', icon: 'coin', rune: false, rarity: 'unknown' } })).toEqual([
      { money: 16, amount: 300, name: '代幣', icon: 'coin', rune: false },
    ])
  })
})

describe('the quest it is on', () => {
  it('is the one whose objectives moved last, else the first to be done with the main story first', () => {
    const qs = [quest(1, 'side', [[0, 10]]), quest(2, 'main', [[1, 3]]), quest(3, 'main', [[3, 3]])]
    expect(activeQuest(qs, null)?.instance).toBe(2)
    expect(activeQuest(qs, 1)?.instance).toBe(1)
    // Done with: not it.
    expect(activeQuest(qs, 3)?.instance).toBe(2)
    expect(activeQuest([quest(4, 'main', [[0, 1]], { status: 'open' })], null)).toBeNull()
  })
  it('tells which moved between two tellings', () => {
    const before = questCounts([quest(1, 'side', [[0, 10]]), quest(2, 'main', [[1, 3]])])
    expect(movedQuest(null, before)).toBeNull()
    expect(movedQuest(before, questCounts([quest(1, 'side', [[1, 10]]), quest(2, 'main', [[1, 3]])]))).toBe(1)
    expect(movedQuest(before, questCounts([quest(1, 'side', [[0, 10]]), quest(2, 'main', [[1, 3]])]))).toBeNull()
    // A quest taken since.
    expect(
      movedQuest(
        before,
        questCounts([quest(1, 'side', [[0, 10]]), quest(2, 'main', [[1, 3]]), quest(5, 'side', [[0, 1]])]),
      ),
    ).toBe(5)
  })
  it('reads as its step and the objective at hand', () => {
    const q = quest(
      1,
      'side',
      [
        [2, 2],
        [0, 10],
      ],
      { stepTitle: '尋找採集地點' },
    )
    q.objectives[1]!.text = '採 %npc,Bug%'
    expect(questLine(q, { npcs: { Bug: '昆蟲群' }, questWords: {} })).toBe('尋找採集地點：採 昆蟲群 0/10')
    expect(questLine(quest(2, 'main', []), { npcs: {}, questWords: {} })).toBe('任務 2')
  })
})
