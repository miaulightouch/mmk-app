import { describe, expect, it } from 'vitest'
import { t } from '@/lib/i18n'
import { sampleCharacter } from '@/dev/character'
import {
  LEFT,
  RIGHT,
  column,
  heldItems,
  known,
  loadShare,
  loadText,
  seenMoneys,
  isCharacter,
  others,
  progressOf,
  wallet,
} from '@/lib/character'
import { sampleProgress } from '@/dev/progress'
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
    expect(loadText({ weight: 869.7, capacity: 1230 })).toBe(t('items.load', { weight: '869.7', capacity: (1230).toLocaleString() }))
    expect(loadText({ weight: null, capacity: 2000 })).toBe(
      t('items.load', { weight: t('items.loadUnknown'), capacity: (2000).toLocaleString() }),
    )
    expect(loadText({ weight: null, capacity: null })).toBeNull()
    expect(loadText(null)).toBeNull()
    expect(loadShare({ weight: 615, capacity: 1230 })).toBe(0.5)
    expect(loadShare({ weight: 2000, capacity: 1230 })).toBe(1)
    expect(loadShare({ weight: null, capacity: 1230 })).toBeNull()
    expect(loadShare({ weight: 1, capacity: 0 })).toBeNull()
  })

  it('knows nothing until something is told', () => {
    const none: Character = {
      id: null,
      name: null,
      job: null,
      level: null,
      combatScore: null,
      zone: 3,
      bag: null,
      accountStorage: null,
      characterStorage: null,
      equipment: [],
      equipmentKnown: false,
    }
    expect(known(null)).toBe(false)
    expect(known(none)).toBe(false)
    expect(known({ ...none, equipmentKnown: true })).toBe(true)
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
    socketables: [],
    equipment: [],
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
        { records: { inventory: { items: [], wallet: [{ money: 3, amount: 1 }], socketables: [], equipment: [] } } },
      ]),
    ).toEqual([3, 16])
  })
  it('names the wallet', () => {
    expect(wallet(inv, { 16: { name: '代幣', icon: 'coin', rune: false, rarity: 'unknown' } })).toEqual([
      { money: 16, amount: 300, name: '代幣', icon: 'coin', rune: false },
    ])
  })
})

describe('the current character', () => {
  const all = sampleProgress().characters
  it('is found among those kept by its key', () => {
    expect(progressOf(sampleCharacter(), all)?.id).toBe(sampleCharacter().id)
    // Not by its name: another character named the same is another one.
    expect(progressOf({ ...sampleCharacter(), id: '5', name: all[0]!.name }, all)).toBeUndefined()
  })
  it('is told apart from a kept one by its key alone', () => {
    expect(isCharacter(sampleCharacter(), all[0])).toBe(true)
    expect(isCharacter({ id: '5' }, { id: all[0]!.id })).toBe(false)
    expect(isCharacter({ id: null }, all[0])).toBe(false)
    expect(isCharacter(null, all[0])).toBe(false)
    expect(isCharacter(sampleCharacter(), undefined)).toBe(false)
  })
  it('is none while its key is not told, never another character', () => {
    expect(progressOf({ ...sampleCharacter(), id: null }, all)).toBeUndefined()
    expect(progressOf(null, all)).toBeUndefined()
  })
})
