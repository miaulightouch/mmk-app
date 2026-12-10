import { describe, expect, it } from 'vitest'
import { plans } from '../enhancePlan'
import type { Gear, InventoryState, RuneEnhance } from '@/types'

/** A piece worn with every field of the contract (a field added to `Gear` breaks this at compile time). */
const gear = (key: number, runeEnhance: RuneEnhance | null): Gear => ({
  slot: 'weapon',
  key,
  enhance: 14,
  attribute: 0,
  baseAttribute: 0,
  durability: null,
  rune: true,
  sockets: 0,
  socketed: 0,
  amplify: 0,
  slotBonus: 0,
  enchanted: false,
  dye: '',
  socketKeys: [],
  runeKey: 0,
  runeEffects: [],
  enchantEffects: [],
  socketEffects: [],
  runeEnhance,
})
const step = {
  step: 15,
  success: 0.03,
  points: 200,
  gold: 386145,
  materials: [{ key: 7, amount: 1207 }],
  catalyst: { key: 8, amount: 5 },
}
const inv: InventoryState = {
  items: [{ key: 7, bag: 1000, accountStorage: 100, characterStorage: 50 }],
  wallet: [],
  socketables: [],
  equipment: [],
}

describe('plans', () => {
  it('takes the next step of each piece that can go further, and what is short of it', () => {
    const r = plans(
      [gear(1, { points: 140, base: 100, steps: [step] }), gear(2, null), gear(3, { points: 0, base: 0, steps: [] })],
      inv,
    )
    expect(r).toHaveLength(1)
    expect(r[0]!.progress).toBeCloseTo(0.4)
    expect(r[0]!.needs).toEqual([{ key: 7, amount: 1207, held: 1150, bag: 1000, storage: 150, lacking: 57 }])
    expect(r[0]!.gold).toBe(386145)
    // The catalyst is a choice: listed with what is held, and never in what is lacking.
    expect(r[0]!.catalyst).toEqual({ key: 8, amount: 5, held: 0, bag: 0, storage: 0, lacking: 5 })
  })
  it('counts nothing held when the inventory is not known', () => {
    const r = plans([gear(1, { points: 0, base: 0, steps: [step] })], null)
    expect(r[0]!.needs[0]).toMatchObject({ held: 0, lacking: 1207 })
  })
})
