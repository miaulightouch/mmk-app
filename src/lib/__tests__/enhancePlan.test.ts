import { describe, expect, it } from 'vitest'
import { plans } from '../enhancePlan'
import type { Gear, InventoryState } from '@/types'

const gear = (key: number, runeEnhance: Gear['runeEnhance']): Gear =>
  ({
    slot: 'weapon',
    key,
    enhance: 14,
    socketKeys: [],
    runeEffects: [],
    enchantEffects: [],
    socketEffects: [],
    runeEnhance,
  }) as unknown as Gear
const step = { step: 15, success: 0.03, points: 100, gold: 386145, materials: [{ key: 7, amount: 1207 }] }
const inv = { items: [{ key: 7, bag: 1000, accountStorage: 100, characterStorage: 50 }] } as unknown as InventoryState

describe('plans', () => {
  it('takes the next step of each piece that can go further, and what is short of it', () => {
    const r = plans(
      [
        gear(1, { points: 140, base: 100, steps: [{ ...step, points: 200 }] }),
        gear(2, null),
        gear(3, { points: 0, base: 0, steps: [] }),
      ],
      inv,
    )
    expect(r).toHaveLength(1)
    expect(r[0]!.progress).toBeCloseTo(0.4)
    expect(r[0]!.needs).toEqual([{ key: 7, amount: 1207, held: 1150, lacking: 57 }])
    expect(r[0]!.gold).toBe(386145)
  })
  it('counts nothing held when the inventory is not known', () => {
    const r = plans([gear(1, { points: 0, base: 0, steps: [step] })], null)
    expect(r[0]!.needs[0]).toMatchObject({ held: 0, lacking: 1207 })
  })
})
