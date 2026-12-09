import { describe, expect, it } from 'vitest'
import { defaultPicks, expand } from '@/lib/recipes'
import type { Recipe } from '@/types'

const r = (amount: number, ...ing: [number, number][]): Recipe => ({
  ingredients: ing.map(([key, n]) => ({ key, amount: n })),
  amount,
  facility: 0,
  start: 0,
})
const none = () => 0

describe('expand', () => {
  it('takes a made item apart into base materials, ceil by what one making gives', () => {
    // 10 = 2 of 20 + 1 of 21, gives 3 at a time; 20 = 5 of 30, gives 1
    const recipes = { 10: [r(3, [20, 2], [21, 1])], 20: [r(1, [30, 5])] }
    const out = expand(new Map([[10, 4]]), () => 0, recipes, none)
    expect(out.made.get(10)).toEqual({ times: 2, amount: 6 })
    expect(out.made.get(20)).toEqual({ times: 4, amount: 4 })
    expect([...out.base]).toEqual([
      [21, 2],
      [30, 20],
    ])
  })

  it('does not take a held item apart, and counts held stock once', () => {
    const recipes = { 10: [r(1, [20, 2])], 20: [r(1, [30, 5])] }
    // 3 of 10 wanted, 1 held; 1 of 20 held: needs 2 makings -> 4 of 20, 1 held -> 3 made -> 15 of 30
    const held = (k: number) => ({ 10: 1, 20: 1 })[k] ?? 0
    const out = expand(new Map([[10, 3]]), held, recipes, none)
    expect(out.made.get(10)?.times).toBe(2)
    expect(out.made.get(20)?.times).toBe(3)
    expect(out.base.get(30)).toBe(15)
  })

  it('an item wanted from two places is made once for both', () => {
    const recipes = { 10: [r(1, [30, 1])], 11: [r(1, [20, 1])], 20: [r(5, [30, 2])] }
    const out = expand(
      new Map([
        [10, 1],
        [11, 1],
        [20, 1],
      ]),
      () => 0,
      recipes,
      none,
    )
    // 20 is wanted 1 direct and 1 from 11: 2 -> one making of 5
    expect(out.made.get(20)).toEqual({ times: 1, amount: 5 })
  })

  it('stops at a loop', () => {
    const recipes = { 1: [r(1, [2, 1])], 2: [r(1, [1, 1])] }
    const out = expand(new Map([[1, 1]]), () => 0, recipes, none)
    expect(out.base.size).toBe(1)
  })

  it('leaves a recipe not out yet alone', () => {
    const recipes = { 10: [{ ...r(1, [20, 1]), start: 100 }] }
    const out = expand(
      new Map([[10, 1]]),
      () => 0,
      recipes,
      none,
      (x) => x.start <= 50,
    )
    expect([...out.base]).toEqual([[10, 1]])
  })

  it('uses the recipe picked', () => {
    const recipes = { 10: [r(1, [20, 1]), r(1, [21, 1])] }
    expect([
      ...expand(
        new Map([[10, 1]]),
        () => 0,
        recipes,
        () => 1,
      ).base,
    ]).toEqual([[21, 1]])
  })
})

describe('defaultPicks', () => {
  it('starts with the recipe of the fewest base materials, one with an unknown item last', () => {
    const recipes = { 10: [r(1, [20, 1], [21, 1], [22, 1]), r(1, [23, 2])], 11: [r(1, [30, 1]), r(1, [31, 1])] }
    const picks = defaultPicks(recipes, (k) => k !== 30)
    expect(picks.get(10)).toBe(1)
    expect(picks.get(11)).toBe(1)
  })

  it('counts through the layers', () => {
    const recipes = { 10: [r(1, [20, 1]), r(1, [21, 4])], 20: [r(1, [30, 9])] }
    expect(defaultPicks(recipes, () => true).get(10)).toBe(1)
  })
})
