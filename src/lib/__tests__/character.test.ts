import { describe, expect, it } from 'vitest'
import { sampleCharacter } from '@/dev/character'
import { LEFT, RIGHT, column, known, loadShare, loadText, others } from '@/lib/character'
import type { Character } from '@/types'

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
