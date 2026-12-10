import { describe, expect, it } from 'vitest'
import { defaultPicks, expand, keptPicks, recipeId, recipeIndex } from '@/lib/recipes'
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
    expect(out.made.get(10)).toEqual({ need: 4, short: 4, times: 2, amount: 6 })
    expect(out.made.get(20)).toEqual({ need: 4, short: 4, times: 4, amount: 4 })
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
    expect(out.made.get(20)).toEqual({ need: 2, short: 2, times: 1, amount: 5 })
  })

  it('three layers, some of each held: what is short of each made item and each base material', () => {
    // 1 (kit) = 2 of 10 + 3 of 30; 10 = 4 of 20 + 1 of 31, gives 2; 20 = 5 of 32.
    const recipes = {
      1: [r(1, [10, 2], [30, 3])],
      10: [r(2, [20, 4], [31, 1])],
      20: [r(1, [32, 5])],
    }
    // 3 kits wanted. Held: 1 kit, 1 of 10, 2 of 20, 4 of 30 (of 6), 0 of 31, 7 of 32.
    const held = (k: number) => ({ 1: 1, 10: 1, 20: 2, 30: 4, 32: 7 })[k] ?? 0
    const out = expand(new Map([[1, 3]]), held, recipes, none)
    // 2 kits made: 4 of 10 and 6 of 30. 10: 1 held, 3 lacking, 2 makings (4 made): 8 of 20, 2 of 31.
    // 20: 2 held, 6 made: 30 of 32, 7 held.
    expect(out.made.get(1)).toEqual({ need: 3, short: 2, times: 2, amount: 2 })
    expect(out.made.get(10)).toEqual({ need: 4, short: 3, times: 2, amount: 4 })
    expect(out.made.get(20)).toEqual({ need: 8, short: 6, times: 6, amount: 6 })
    expect(new Map(out.total)).toEqual(
      new Map([
        [30, 6],
        [31, 2],
        [32, 30],
      ]),
    )
    expect(new Map(out.base)).toEqual(
      new Map([
        [30, 2],
        [31, 2],
        [32, 23],
      ]),
    )
  })

  it('made with every material held: no base material short, the made item still short of what is not held', () => {
    // As seen on 12/10: a kit of 5 + 4 + 10, each held in full (one only in storage), none of the kit held.
    const recipes = { 1: [r(1, [10, 5], [11, 4], [12, 10])] }
    const held = (k: number) => ({ 10: 11, 11: 8, 12: 900 })[k] ?? 0
    const out = expand(new Map([[1, 1]]), held, recipes, none)
    expect(out.base.size).toBe(0)
    expect(out.made.get(1)).toEqual({ need: 1, short: 1, times: 1, amount: 1 })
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
  it('starts with the recipe of the fewest base materials, then the first listed', () => {
    const recipes = { 10: [r(1, [20, 1], [21, 1], [22, 1]), r(1, [23, 2])], 11: [r(1, [30, 1]), r(1, [31, 1])] }
    const picks = defaultPicks(recipes)
    expect(picks.get(10)).toBe(1)
    expect(picks.get(11), 'a tie: the first').toBe(0)
  })

  it('counts through the layers', () => {
    const recipes = { 10: [r(1, [20, 1]), r(1, [21, 4])], 20: [r(1, [30, 9])] }
    expect(defaultPicks(recipes).get(10)).toBe(1)
  })

  it('does not rank by names: a material with no name counts as any other', () => {
    // 40 has no name in the client, 41 has one: the ranking only sees keys and amounts, so 1 of 40 is the fewer.
    const recipes = { 10: [r(1, [40, 1]), r(1, [41, 50])] }
    expect(defaultPicks(recipes).get(10)).toBe(0)
    // The same with the two materials' keys swapped round.
    expect(defaultPicks({ 10: [r(1, [41, 1]), r(1, [40, 50])] }).get(10)).toBe(0)
  })

  it('never takes a way that leads back to the item over a real one, however many base materials that takes', () => {
    // 10: listed first, from 11, which is made from 10 (a loop); second, from 11 of 20, each 20 from 110 of 30:
    // 1210 base materials, more than the 1000 a loop used to count for (a real rune shard recipe comes to 1207).
    const recipes = { 10: [r(1, [11, 1]), r(1, [20, 11])], 11: [r(1, [10, 1])], 20: [r(1, [30, 110])] }
    expect(defaultPicks(recipes).get(10)).toBe(1)
  })

  it('an item met inside another item’s loop is worked out again for itself', () => {
    // While 10 is worked out, 11 (made from 10) is met in 10's loop. 11's own cost is 10's real one, 5 of 20; so 12
    // is cheaper from 11 (5) than from 7 of 21. Keeping what 11 came to inside 10's loop would pick the 21s.
    const recipes = {
      10: [r(1, [11, 1]), r(1, [20, 5])],
      11: [r(1, [10, 1])],
      12: [r(1, [11, 1]), r(1, [21, 7])],
    }
    const picks = defaultPicks(recipes)
    expect(picks.get(10)).toBe(1)
    expect(picks.get(12)).toBe(0)
  })

  it('when every way leads back, the first listed', () => {
    const recipes = { 10: [r(1, [11, 1]), r(1, [11, 2])], 11: [r(1, [10, 1])] }
    expect(defaultPicks(recipes).get(10)).toBe(0)
  })

  it('a material taken 0 times adds nothing, even one in a loop', () => {
    // 0 of 11 (a loop through 10) and 3 of 20: 3, fewer than 4 of 21.
    const recipes = { 10: [r(1, [11, 0], [20, 3]), r(1, [21, 4])], 11: [r(1, [10, 1])] }
    expect(defaultPicks(recipes).get(10)).toBe(0)
  })
})
describe('recipe picks', () => {
  const a = r(1, [20, 2], [21, 1])
  const b = r(1, [22, 3])

  it('tells a recipe by what it is, whatever the order of its materials or its place in the list', () => {
    const a2: Recipe = { ...a, ingredients: [...a.ingredients].reverse() }
    expect(recipeId(a2)).toBe(recipeId(a))
    expect(recipeId(a)).not.toBe(recipeId(b))
    expect(recipeId({ ...a, facility: 3 })).not.toBe(recipeId(a))
    // When it opens is not part of it: no item in the TW or JP clients has two recipes that differ only there.
    expect(recipeId({ ...a, start: 1_800_000_000 })).toBe(recipeId(a))
    expect(recipeIndex({ 10: [a, b] }, 10, recipeId(b))).toBe(1)
    expect(recipeIndex({ 10: [b, a] }, 10, recipeId(b)), 'the list reordered').toBe(0)
  })

  it('drops a pick the game data no longer has, so the item goes back to its default', () => {
    const picks = { 10: recipeId(b), 11: recipeId(a) }
    // 10's recipe b changed (takes 4 now); 11 is gone.
    const kept = keptPicks({ 10: [a, r(1, [22, 4])] }, picks)
    expect(kept).toEqual({})
    expect(recipeIndex({ 10: [a, r(1, [22, 4])] }, 10, recipeId(b))).toBe(-1)
    // Nothing stale: the same object back.
    expect(keptPicks({ 10: [a, b], 11: [a] }, picks)).toBe(picks)
  })
})
