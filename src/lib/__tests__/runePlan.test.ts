import { describe, expect, it } from 'vitest'
import type { Gear, HitView, Socketable } from '@/types'
import { gearEffects, shownEffects, suggest, sumEffects, swapRatio } from '@/lib/runePlan'

const hit = (amount: number, over: Partial<HitView> = {}, steps: { kind: string; factor: number }[] = []): HitView =>
  ({
    t: 0,
    seq: 0,
    src: 1,
    dst: 2,
    skill: 3,
    amount,
    crit: false,
    tags: [],
    absorbed: 0,
    calc: {
      attack: 1000,
      coef: 1,
      enhance: 1,
      base: 1000,
      steps: steps.map((s) => ({ ...s, inferred: false, sources: [] })),
      predicted: amount,
      defence: null,
      target: null,
      rest: 1,
      variance: 0.05,
      missing: [],
    },
    ...over,
  }) as HitView

const gem = (value: number, kind: 'attack' | 'damage' | 'critRate' | 'text' = 'damage'): Socketable => ({
  name: 'g',
  icon: '',
  rune: false,
  rarity: 'unknown',
  effects: [{ text: '', kind, value }],
})

describe('swapRatio', () => {
  it('moves the damage bonus step by its share', () => {
    // dmg step 1.2 → 1.3 with +0.1 more.
    const hits = [hit(100, {}, [{ kind: 'dmg', factor: 1.2 }])]
    const { ratio } = swapRatio(hits, {}, { damage: 0.1 })
    expect(ratio).toBeCloseTo(1.3 / 1.2)
  })
  it('counts a bonus no step has yet from 1', () => {
    expect(swapRatio([hit(100)], {}, { damage: 0.1 }).ratio).toBeCloseTo(1.1)
  })
  it('takes the removed effect off', () => {
    // The gear gives the removed 0.1 on top of the steps' (none here).
    expect(swapRatio([hit(100)], { damage: 0.1 }, { damage: 0.1 }, { damage: 0.1 }).ratio).toBe(1)
    expect(swapRatio([hit(100)], { damage: 0.1 }, {}, { damage: 0.1 }).ratio).toBeCloseTo(1 / 1.1)
  })
  it('changes the expected share of critical hits', () => {
    const hits = [hit(100, { crit: true }, [{ kind: 'crit', factor: 2.4 }]), hit(100), hit(100), hit(100)]
    // 25% → 35%: (1+.35×1.4)/(1+.25×1.4)
    expect(swapRatio(hits, {}, { critRate: 0.1 }, {}, 2.4).ratio).toBeCloseTo((1 + 0.35 * 1.4) / (1 + 0.25 * 1.4))
  })
  it("takes the crit multiplier from the core's rules, not from a number of its own", () => {
    const hits = [hit(100, { crit: true }), hit(100)]
    // 50% → 60% with the core's ×2: (1+.6)/(1+.5).
    expect(swapRatio(hits, {}, { critRate: 0.1 }, {}, 2).ratio).toBeCloseTo(1.6 / 1.5)
    // +0.5 crit damage on the crit hit: (2+.5)/2 on half the damage.
    expect(swapRatio(hits, {}, { critDamage: 0.5 }, {}, 2).ratio).toBeCloseTo((125 + 100) / 200)
  })
  it("works out no crit change without the core's crit multiplier", () => {
    const hits = [hit(100, { crit: true }, [{ kind: 'crit', factor: 2.4 }]), hit(100)]
    expect(swapRatio(hits, {}, { critRate: 0.1 })).toEqual({ ratio: 1, used: 0 })
    expect(swapRatio(hits, {}, { critDamage: 0.1 })).toEqual({ ratio: 1, used: 0 })
    // What needs no crit multiplier is still worked out.
    expect(swapRatio(hits, {}, { damage: 0.1 }).ratio).toBeCloseTo(1.1)
  })
  it('leaves out hits without a receipt', () => {
    expect(swapRatio([hit(100, { calc: null })], {}, { damage: 1 })).toEqual({ ratio: 1, used: 0 })
  })
})

describe('suggest', () => {
  const sockets = { 1: gem(0.02), 2: gem(0.05), 3: gem(0, 'text') }
  const gear = [
    {
      slot: 'weapon',
      key: 9,
      socketKeys: [1, 0],
      runeEffects: [],
      enchantEffects: [],
      socketEffects: [],
      runeEnhance: null,
    },
  ] as unknown as Gear[]
  it('ranks swaps best first and skips what changes nothing', () => {
    const got = suggest(
      gear,
      sockets,
      [
        { key: 2, count: 1 },
        { key: 3, count: 4 },
      ],
      [hit(100)],
      2.4,
    )
    // Gem 3 is words only: into the empty socket it changes nothing; over gem 1 it only loses.
    expect(got.map((s) => [s.socket, s.to])).toEqual([
      [1, 2],
      [0, 2],
      [0, 3],
    ])
    expect(got[0]!.change).toBeCloseTo(0.05)
    expect(got[2]!.change).toBeLessThan(0)
  })
  it('sums what is counted and leaves the words', () => {
    expect(
      sumEffects([
        { text: 'a', kind: 'damage', value: 0.1 },
        { text: 'b', kind: 'text', value: 0 },
      ]),
    ).toEqual({ damage: 0.1 })
  })
  it('gathers sockets, rune and enchantment', () => {
    const g = {
      socketKeys: [1, 0],
      runeEffects: [{ text: 'r', kind: 'text', value: 0 }],
      enchantEffects: [],
      socketEffects: [],
      runeEnhance: null,
    } as unknown as Gear
    expect(gearEffects(g, sockets)).toHaveLength(2)
  })
})

describe('shownEffects', () => {
  const eff = (text: string) => ({ text, kind: 'text', value: 0 }) as const
  const sockets: Record<number, Socketable> = {
    1: { name: 'gem', icon: '', rune: false, rarity: 'unknown', effects: [eff('table gem')] },
    2: { name: 'rune', icon: '', rune: true, rarity: 'unknown', effects: [eff('table rune')] },
  }
  it('shows what the core tells, rolls included', () => {
    expect(shownEffects([eff('own')], 1, sockets)).toEqual([eff('own')])
  })
  it('falls back to the table only for a rune', () => {
    expect(shownEffects([], 2, sockets)).toEqual([eff('table rune')])
    expect(shownEffects(undefined, 2, sockets)).toEqual([eff('table rune')])
  })
  it('shows a gem with none as none, not the table (which lacks its rolls)', () => {
    expect(shownEffects([], 1, sockets)).toEqual([])
    expect(shownEffects([], 99, sockets)).toEqual([])
  })
})
