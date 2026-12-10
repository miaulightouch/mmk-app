// What the app's recipe rules (src/lib/recipes.ts) make of a set of recipes, worked out by the app's own code: the
// items made in more than one way, each way's `recipeId` and cost and which one the app starts with; recipes of one
// item that `recipeId` cannot tell apart, and how many such pairs differ in when they open or in their source; how
// many items cost over 1000 base materials, the costliest, and how many can only be got through a loop.
//   node --experimental-strip-types tools/recipe-stats.ts <recipes.json>
// <recipes.json>: a local file holding the game data's recipes as the app has them (item key → its recipes, each
// `ingredients` (`key`, `amount`), `amount`, `facility`, `start`), each with its `source` too where known (the app
// does not carry it). It is never part of this repository.
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import { defaultPicks, recipeCosts, recipeId } from '../src/lib/recipes.ts'
import type { Recipe } from '../src/types.ts'

/** A recipe as the file holds it: the app's, and where it comes from (a number; missing: not known). */
export type DumpedRecipe = Recipe & { source?: number }

/** A cost as printed: up to 4 decimals, no trailing zeros; `inf` for one only a loop gives. */
function num(x: number): string {
  return Number.isFinite(x) ? String(Number(x.toFixed(4))) : 'inf'
}

/** The report's lines, one a count. */
export function recipeStats(recipes: Record<number, DumpedRecipe[]>): string[] {
  const costs = recipeCosts(recipes)
  const picks = defaultPicks(recipes)
  const keys = Object.keys(recipes)
    .map(Number)
    .sort((a, b) => a - b)
  const out: string[] = []

  // Recipes of one item alike in what `recipeId` tells them by, and the pairs among them that differ elsewhere.
  let groups = 0
  let byStart = 0
  let bySource = 0
  let sourceUnknown = 0
  for (const k of keys) {
    const alike = new Map<string, DumpedRecipe[]>()
    for (const r of recipes[k] ?? []) {
      const id = recipeId(r)
      alike.set(id, [...(alike.get(id) ?? []), r])
    }
    for (const g of alike.values()) {
      if (g.length < 2) continue
      groups++
      g.forEach((x, a) => {
        for (const y of g.slice(a + 1)) {
          if (x.start !== y.start) byStart++
          if (x.source === undefined || y.source === undefined) sourceUnknown++
          else if (x.source !== y.source) bySource++
        }
      })
    }
  }
  out.push(`recipes.same_id_groups ${groups}`)
  out.push(`recipes.same_id_pairs_differing_in_start ${byStart}`)
  out.push(`recipes.same_id_pairs_differing_in_source ${bySource}`)
  if (sourceUnknown) out.push(`recipes.same_id_pairs_source_not_known ${sourceUnknown}`)

  const several = keys.filter((k) => (recipes[k]?.length ?? 0) > 1)
  out.push(`recipes.items_with_several ${several.length}`)
  for (const k of several) {
    const each = costs.each(k)
    const ways = (recipes[k] ?? []).map((r, i) => `${recipeId(r)} = ${num(each[i] ?? NaN)}`)
    out.push(`recipes.several ${k} default ${picks.get(k)}: ${ways.join('; ')}`)
  }

  const best = keys.map((k) => [k, costs.item(k)] as const)
  const finite = best.filter(([, c]) => Number.isFinite(c))
  out.push(`recipes.items_only_through_loops ${best.length - finite.length}`)
  out.push(`recipes.items_costing_over_1000 ${finite.filter(([, c]) => c > 1000).length}`)
  // The costliest; on a tie, the lowest key.
  const top = finite.reduce<readonly [number, number] | undefined>((m, x) => (!m || x[1] > m[1] ? x : m), undefined)
  if (top) out.push(`recipes.costliest ${top[0]} ${num(top[1])}`)
  return out
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const file = process.argv[2]
  if (!file) {
    console.error('usage: node --experimental-strip-types tools/recipe-stats.ts <recipes.json>')
    process.exit(2)
  }
  const recipes = JSON.parse(readFileSync(file, 'utf8')) as Record<number, DumpedRecipe[]>
  for (const line of recipeStats(recipes)) console.log(line)
}
