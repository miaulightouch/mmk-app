// What the app's recipe rules (src/lib/recipes.ts) make of a set of recipes, worked out by the app's own code:
// for each item made in more than one way, what each way costs and which one the app starts with; how many items
// cost over 1000 base materials, the costliest, and how many can only be got through a loop.
//   node --experimental-strip-types tools/recipe-stats.ts <recipes.json>
// <recipes.json>: a local file holding the game data's recipes as the app has them (item key → its recipes, each
// `ingredients` (`key`, `amount`), `amount`, `facility`, `start`). It is never part of this repository.
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import { defaultPicks, recipeCosts, recipeId } from '../src/lib/recipes.ts'
import type { Recipe } from '../src/types.ts'

/** A cost as printed: up to 4 decimals, no trailing zeros; `inf` for one only a loop gives. */
function num(x: number): string {
  return Number.isFinite(x) ? String(Number(x.toFixed(4))) : 'inf'
}

/** The report's lines, one a count. */
export function recipeStats(recipes: Record<number, Recipe[]>): string[] {
  const costs = recipeCosts(recipes)
  const picks = defaultPicks(recipes)
  const keys = Object.keys(recipes)
    .map(Number)
    .sort((a, b) => a - b)
  const out: string[] = []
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
  const recipes = JSON.parse(readFileSync(file, 'utf8')) as Record<number, Recipe[]>
  for (const line of recipeStats(recipes)) console.log(line)
}
