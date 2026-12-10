// Taking the materials a list of products needs apart into the base ones: an item the game makes (from other items)
// is replaced, layer by layer, by what it takes, unless it is already held. What is held is pooled (bag and storages)
// and counted once, from the top layer down.
import type { Recipe } from '@/types'

/** The index, in the item's list, of the recipe to use (always one that is in the list). */
export type Pick = (key: number) => number

/**
 * What tells a recipe apart from the item's others, kept across game data updates (an index is not: the list may be
 * reordered or grow): where it is made, how many it gives, and what it takes (by key, sorted).
 *
 * When it opens (`start`) is left out: a judgement from the game data as it is now (2026-12-10, TW and JP clients
 * read by core), where no item has two recipes alike in all of these (so none that differ only in `start`). Should one
 * appear, the two would share an id and a pick would land on the first of them.
 */
export function recipeId(r: Recipe): string {
  const ing = r.ingredients
    .map((i) => `${i.key}x${i.amount}`)
    .sort()
    .join(',')
  return `${r.facility}/${r.amount}/${ing}`
}

/** What one base material (an item with no recipe) counts for. */
const BASE_COST = 1

/**
 * What an item met again while its own cost is being worked out (a loop) costs: more than any real way, however
 * large. Costs multiply down the layers, so no finite number is sure to be more (a real rune shard recipe already
 * comes to 1207); a recipe that leads back to what it makes is only picked when every recipe does.
 */
const LOOP_COST = Infinity

/** What an expansion comes to. */
export type Expansion = {
  /** Base materials still to get, by item key (what is held already taken off). */
  base: Map<number, number>
  /** Base materials in all (before what is held is taken off), by item key. */
  total: Map<number, number>
  /** Items to make, by item key (see `Made`). */
  made: Map<number, Made>
}

/** An item made on the way: how many are wanted of it in all (`need`), how many of those are not held (`short`), how
    many times it is made and what the made ones come to. */
export type Made = { need: number; short: number; times: number; amount: number }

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

/** What items and their recipes cost, in base materials (see `recipeCosts`). */
export type RecipeCosts = {
  /** What each of the item's recipes costs, as listed (none: it has no recipe). */
  each: (key: number) => number[]
  /** What the item costs: its cheapest recipe; 1 with none (a base material); Infinity when every way loops. */
  item: (key: number) => number
}

/**
 * Costs in base materials, all in: every item with no recipe counts 1 each, whatever it is; a recipe counts what its
 * ingredients count, each times its amount, over what one making gives; an item counts its cheapest recipe. A recipe
 * that leads back to the item it makes (a loop) costs Infinity, so it is never cheaper than one that does not, however
 * many base materials that one takes.
 */
export function recipeCosts(recipes: Record<number, Recipe[]>): RecipeCosts {
  // A cost and how far up it leans on items still being worked out (`open`, by depth; Infinity: on none). A cost
  // that met an item further up came out without that item's loop in it, which is right only below that item: it is
  // not kept as the item's own (`memo` keeps only costs that met no open item above them).
  type Cost = { cost: number; low: number }
  const memo = new Map<number, number>()
  const open = new Map<number, number>()
  const cost = (r: Recipe): Cost => {
    let sum = r.amount > 0 ? 0 : 1
    let low = Infinity
    for (const i of r.ingredients) {
      if (i.amount === 0) continue // takes none: whatever it costs (a loop's Infinity too) adds nothing
      const c = itemCost(i.key)
      sum += (i.amount * c.cost) / Math.max(r.amount, 1)
      low = Math.min(low, c.low)
    }
    return { cost: sum, low }
  }
  // The costs of each of `key`'s recipes, with `key` open while they are worked out.
  const costs = (key: number, list: Recipe[]): { each: number[]; low: number } => {
    const depth = open.size
    open.set(key, depth)
    const each: number[] = []
    let low = Infinity
    for (const r of list) {
      const c = cost(r)
      each.push(c.cost)
      low = Math.min(low, c.low)
    }
    open.delete(key)
    return { each, low: low >= depth ? Infinity : low }
  }
  const itemCost = (key: number): Cost => {
    const hit = memo.get(key)
    if (hit !== undefined) return { cost: hit, low: Infinity }
    const depth = open.get(key)
    if (depth !== undefined) return { cost: LOOP_COST, low: depth } // met again while it is being worked out
    const list = recipes[key]
    if (!list?.length) {
      memo.set(key, BASE_COST)
      return { cost: BASE_COST, low: Infinity }
    }
    const { each, low } = costs(key, list)
    const best = Math.min(...each)
    if (low === Infinity) memo.set(key, best)
    return { cost: best, low }
  }
  return { each: (key) => costs(key, recipes[key] ?? []).each, item: (key) => itemCost(key).cost }
}

/**
 * The recipe to start with for each item made in more than one way: the one that costs the fewest base materials in
 * all (`recipeCosts`), then the first listed. Whether a base material can be got at all is not known here: no field
 * of the game data says it.
 */
export function defaultPicks(recipes: Record<number, Recipe[]>): Map<number, number> {
  const costs = recipeCosts(recipes)
  const out = new Map<number, number>()
  for (const [k, list] of Object.entries(recipes)) {
    if (list.length < 2) continue
    let at = 0
    let low = Infinity
    costs.each(Number(k)).forEach((c, i) => {
      if (c < low) {
        low = c
        at = i
      }
    })
    out.set(Number(k), at)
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
  const made = new Map<number, Made>()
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
    made.set(key, { need, short: lack, times, amount: times * r.amount })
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
