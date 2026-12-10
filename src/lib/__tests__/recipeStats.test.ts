import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterAll, describe, expect, it } from 'vitest'
import { recipeStats, type DumpedRecipe } from '../../../tools/recipe-stats'
import type { Recipe } from '@/types'

const r = (amount: number, ...ing: [number, number][]): Recipe => ({
  ingredients: ing.map(([key, n]) => ({ key, amount: n })),
  amount,
  facility: 0,
  start: 0,
})

// Built here, nothing from a client. 10: a loop (via 11, made from 10) listed first, and a real way of 1210 (11 of 20,
// each 110 of 30). 12: through 11 (whose own cost is 10's, 1210) or 2000 of 21. 13: both ways loop through 14 (made
// from 13 only). 15: 3 of 22 make 2 (1.5), or 2 of 23. 10, 11 and 12 tie as the costliest: the lowest key is named.
const recipes: Record<number, Recipe[]> = {
  10: [r(1, [11, 1]), r(1, [20, 11])],
  11: [r(1, [10, 1])],
  12: [r(1, [11, 1]), r(1, [21, 2000])],
  13: [r(1, [14, 1]), r(1, [14, 2])],
  14: [r(1, [13, 1])],
  15: [r(2, [22, 3]), r(1, [23, 2])],
  20: [r(1, [30, 110])],
}

const want = [
  'recipes.same_id_groups 0',
  'recipes.same_id_pairs_differing_in_start 0',
  'recipes.same_id_pairs_differing_in_source 0',
  'recipes.items_with_several 4',
  'recipes.several 10 default 1: 0/1/11x1 = inf; 0/1/20x11 = 1210',
  'recipes.several 12 default 0: 0/1/11x1 = 1210; 0/1/21x2000 = 2000',
  'recipes.several 13 default 0: 0/1/14x1 = inf; 0/1/14x2 = inf',
  'recipes.several 15 default 0: 0/2/22x3 = 1.5; 0/1/23x2 = 2',
  'recipes.items_only_through_loops 2',
  'recipes.items_costing_over_1000 3',
  'recipes.costliest 10 1210',
]

describe('tools/recipe-stats', () => {
  const dir = mkdtempSync(join(tmpdir(), 'recipe-stats-'))
  afterAll(() => rmSync(dir, { recursive: true, force: true }))

  it('works the counts out with the app’s own rules', () => {
    expect(recipeStats(recipes)).toEqual(want)
  })

  it('finds the recipes recipeId cannot tell apart, and how the pairs among them differ', () => {
    // 10: a, a opening later, a from another source; 11: a, and a with its ingredients the other way round and no
    // source in the file. All alike to recipeId.
    const a: DumpedRecipe = { ...r(1, [20, 2], [21, 1]), source: 1 }
    const alike: Record<number, DumpedRecipe[]> = {
      10: [a, { ...a, start: 100 }, { ...a, source: 2 }],
      11: [a, { ...r(1, [21, 1], [20, 2]) }],
    }
    expect(recipeStats(alike)).toEqual([
      'recipes.same_id_groups 2',
      'recipes.same_id_pairs_differing_in_start 2',
      'recipes.same_id_pairs_differing_in_source 2',
      'recipes.same_id_pairs_source_not_known 1',
      'recipes.items_with_several 2',
      'recipes.several 10 default 0: 0/1/20x2,21x1 = 3; 0/1/20x2,21x1 = 3; 0/1/20x2,21x1 = 3',
      'recipes.several 11 default 0: 0/1/20x2,21x1 = 3; 0/1/20x2,21x1 = 3',
      'recipes.items_only_through_loops 0',
      'recipes.items_costing_over_1000 0',
      'recipes.costliest 10 3',
    ])
  })
  it('prints them, run on a recipes file', () => {
    const file = join(dir, 'recipes.json')
    writeFileSync(file, JSON.stringify(recipes))
    const out = execFileSync(
      process.execPath,
      ['--experimental-strip-types', '--no-warnings', 'tools/recipe-stats.ts', file],
      { encoding: 'utf8' },
    )
    expect(out.trimEnd().split(/\r?\n/)).toEqual(want)
  })
})
