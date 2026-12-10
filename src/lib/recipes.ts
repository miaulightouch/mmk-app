// Taking the materials a list of products needs apart into the base ones: an item the game makes (from other items)
// is replaced, layer by layer, by what it takes, unless it is already held. What is held is pooled (bag and storages)
// and counted once, from the top layer down.
import type { Recipe } from '@/types'

/** The index, in the item's list, of the recipe to use (always one that is in the list). */
export type Pick = (key: number) => number

/**
 * What tells a recipe apart from the item's others, kept across game data updates (an index is not: the list may be
 * reordered or grow): where it is made, how many it gives, and what it takes (by key, sorted).
 */
export function recipeId(r: Recipe): string {
  const ing = r.ingredients
    .map((i) => `${i.key}x${i.amount}`)
    .sort()
    .join(',')
  return `${r.facility}/${r.amount}/${ing}`
}

/**
 * INFERRED (推論): what an item that is not made costs, as base materials, when the client gives it no name. Such an
 * item is taken to be one that cannot be got (no name: not shown anywhere in the game), so a recipe with it is put
 * after the others; an item met again while its own cost is being worked out (a loop) costs the same.
 */
const UNKNOWN_COST = 1000

/** What an expansion comes to. */
export type Expansion = {
  /** Base materials still to get, by item key (what is held already taken off). */
  base: Map<number, number>
  /** Base materials in all (before what is held is taken off), by item key. */
  total: Map<number, number>
  /** Items to make, by item key: how many times each is made, and what the made ones come to. */
  made: Map<number, { times: number; amount: number }>
}

/** The recipe of `key` to use now (`pick` gives an index in the list). */
export function chosen(recipes: Record<number, Recipe[]>, key: number, pick: Pick): Recipe | undefined {
  const list = recipes[key]
  if (!list?.length) return undefined
  return list[pick(key)]
}

/** The index of the recipe of `key` that `id` (a `recipeId`) names; -1: none of them (the game data changed). */
export function recipeIndex(recipes: Record<number, Recipe[]>, key: number, id: string): number {
  return recipes[key]?.findIndex((r) => recipeId(r) === id) ?? -1
}

/** `picks` (item key → `recipeId`) without the ones the game data no longer has; the same object when none goes. */
export function keptPicks(recipes: Record<number, Recipe[]>, picks: Record<number, string>): Record<number, string> {
  const stale = Object.entries(picks).filter(([k, id]) => recipeIndex(recipes, Number(k), id) < 0)
  if (!stale.length) return picks
  const next = { ...picks }
  for (const [k] of stale) delete next[Number(k)]
  return next
}

/**
 * The cheapest recipe to start with for each item made in more than one way: the one with the fewest base materials
 * in all, those with an item not known by name (`known` says) after the others, then the first listed.
 * INFERRED (推論): an item with a name and no recipe is a base material that can be got (cost 1 each); one with no
 * name costs UNKNOWN_COST.
 */
export function defaultPicks(recipes: Record<number, Recipe[]>, known: (key: number) => boolean): Map<number, number> {
  const memo = new Map<number, number>()
  const cost = (key: number, via?: Recipe): number => {
    const r = via ?? recipes[key]?.[0]
    if (!r) return known(key) ? 1 : UNKNOWN_COST
    let sum = r.amount > 0 ? 0 : 1
    for (const i of r.ingredients) sum += (i.amount * itemCost(i.key)) / Math.max(r.amount, 1)
    return sum
  }
  const itemCost = (key: number): number => {
    const hit = memo.get(key)
    if (hit !== undefined) return hit
    memo.set(key, UNKNOWN_COST) // met again while it is being worked out: a loop, the dearest
    const list = recipes[key]
    let best: number
    if (!list?.length) best = known(key) ? 1 : UNKNOWN_COST
    else best = Math.min(...list.map((r) => cost(key, r)))
    memo.set(key, best)
    return best
  }
  const out = new Map<number, number>()
  for (const [k, list] of Object.entries(recipes)) {
    if (list.length < 2) continue
    const key = Number(k)
    let at = 0
    let low = Infinity
    list.forEach((r, i) => {
      const c = cost(key, r)
      if (c < low) {
        low = c
        at = i
      }
    })
    out.set(key, at)
  }
  return out
}

/**
 * Take `wanted` (item key → amount) apart. `held` is what is held of an item; an item with a recipe and not enough
 * held is made (times = ceil of what is lacking over what one making gives) and what it takes is wanted in turn.
 * An item is worked out once, when everything that takes it has been, so what is wanted of it from two places is
 * made together. `usable` says whether a recipe may be used now (one not out yet may not); an item with none is a
 * base material.
 */
export function expand(
  wanted: Map<number, number>,
  held: (key: number) => number,
  recipes: Record<number, Recipe[]>,
  pick: Pick,
  usable: (r: Recipe) => boolean = () => true,
): Expansion {
  const base = new Map<number, number>()
  const total = new Map<number, number>()
  const made = new Map<number, { times: number; amount: number }>()
  const add = (m: Map<number, number>, key: number, n: number) => m.set(key, (m.get(key) ?? 0) + n)
  const recipeOf = (key: number) => {
    const r = chosen(recipes, key, pick)
    return r && usable(r) && r.amount > 0 ? r : undefined
  }
  // Parents before what they take: the reverse of a depth-first post-order. An item met again on the way down is a
  // loop: it is wanted as it is.
  const order: number[] = []
  const state = new Map<number, 1 | 2>()
  const loops = new Set<string>()
  const visit = (key: number) => {
    state.set(key, 1)
    for (const i of recipeOf(key)?.ingredients ?? []) {
      if (state.get(i.key) === 1) loops.add(`${key}:${i.key}`)
      else if (!state.has(i.key)) visit(i.key)
    }
    state.set(key, 2)
    order.push(key)
  }
  for (const key of wanted.keys()) if (!state.has(key)) visit(key)
  order.reverse()

  const demand = new Map(wanted)
  for (const key of order) {
    const need = demand.get(key) ?? 0
    if (need <= 0) continue
    const r = recipeOf(key)
    const own = Math.max(held(key), 0)
    const use = Math.min(own, need)
    if (!r) {
      add(total, key, need)
      if (need > use) add(base, key, need - use)
      continue
    }
    const lack = need - use
    if (lack <= 0) continue
    const times = Math.ceil(lack / r.amount)
    made.set(key, { times, amount: times * r.amount })
    for (const i of r.ingredients) {
      if (loops.has(`${key}:${i.key}`)) {
        // A loop: taken as it is.
        add(total, i.key, i.amount * times)
        add(base, i.key, i.amount * times)
      } else add(demand, i.key, i.amount * times)
    }
  }
  return { base, total, made }
}
