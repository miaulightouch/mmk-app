import { create } from '@bufbuild/protobuf'
import { describe, expect, it } from 'vitest'
import {
  CraftingRecipeSchema, ProcessingRecipeSchema, RecipeItemKind as Kind, RecipeItemSchema,
} from '../../proto/gen/mmk_pb'
import { recipePlan } from '../recipePlan'

function item(key: number, quantity?: number, kind = Kind.ITEM) {
  return create(RecipeItemSchema, { key: String(key), quantity, kind })
}
const crafting = (key: number, products: ReturnType<typeof item>[], materials: ReturnType<typeof item>[]) =>
  create(CraftingRecipeSchema, { key: String(key), products, materials })
const a = crafting(1, [item(1, 2)], [item(2, 3), item(3, 1)])
const b = create(CraftingRecipeSchema, {
  key: '2', products: [item(2, 4)], materials: [item(4, 2)], additionalReward: item(4, 1),
})
const c = create(ProcessingRecipeSchema, { key: '1', product: item(3, 1), materials: [item(4, 1), item(4, 1)] })
const d = crafting(4, [item(4, 3)], [item(5, 5)])
const bag = new Map([[1, 1n], [2, 1n], [4, 1n], [5, 4n]])
const payment = new Map([[1, 5n]])

describe('recipe shortages', () => {
  it('combines branches, repeated rows and direct purchases before using each bag stack once', () => {
    for (const crafts of [[a, b, d], [d, b, a]]) {
      const calculate = recipePlan(crafts, [c])
      const plan = calculate(payment, bag)
      expect(plan.steps.map(s => [s.item, s.batches]).sort()).toEqual([[1, 2n], [2, 2n], [3, 2n], [4, 3n]])
      expect(plan.steps.at(-1)).toMatchObject({ item: 4, needed: 8n, shortage: 7n })
      expect(plan.materials).toEqual([{ item: 5, needed: 15n, shortage: 11n, bag: 4n }])
      expect(plan.unresolved).toEqual([])
      const combined = calculate(new Map([[4, 2n], [1, 5n]]), bag)
      expect(combined.steps.at(-1)).toMatchObject({ item: 4, needed: 10n, shortage: 9n, batches: 3n })
      expect(combined.materials).toEqual(plan.materials)
      expect(calculate(new Map([[1, 1n]]), bag).steps).toEqual([])
      const enough = calculate(payment, new Map([...bag, [4, 8n]]))
      expect(enough.materials).toEqual([])
      expect(enough.steps).toHaveLength(3)
    }
  })

  it('never converts large demands or batch counts to floating point', () => {
    const plan = recipePlan([d], [])(new Map([[4, 27021597764222977n]]), new Map())
    expect(plan.steps[0]?.batches).toBe(9007199254740993n)
    expect(plan.materials[0]?.shortage).toBe(45035996273704965n)
  })

  it.each([
    ['multiple', [d, crafting(5, [item(4)], [])], [c]],
    ['multiple', [d], [c, create(ProcessingRecipeSchema, { key: '2', product: item(4), materials: [] })]],
    ['unsupported', [crafting(4, [item(4, 1), item(9, 1, Kind.TOOL)], [item(5, 2)])], [c]],
    ['unsupported', [crafting(4, [item(4, 1)], [])], [c]],
    ['unsupported', [crafting(4, [item(4, 1)], [item(5, 2, Kind.QUEST_ITEM)])], [c]],
    ['unsupported', [crafting(4, [item(4, 1)], [item(5, 2, Kind.EQUIPMENT)])], [c]],
    ['unsupported', [crafting(4, [item(4, 1)], [item(5)])], [c]],
    ['unsupported', [crafting(4, [item(4, 1)], [item(5, 0)])], [c]],
    ['unsupported', [crafting(4, [item(4, 0)], [item(5, 1)])], [c]],
    ['unsupported', [crafting(4, [item(4, -2)], [item(5, 1)])], [c]],
    ['unsupported', [crafting(4, [item(4, 1)], [item(5, 0.5)])], [c]],
    ['unsupported', [crafting(4, [item(4)], [item(5, 1)])], [c]],
    ['cycle', [crafting(4, [item(4, 1)], [item(4, 1)])], [c]],
    ['cycle', [d, crafting(5, [item(5, 1)], [item(4, 1)])], [c]],
  ] as const)('stops at a net shortage for %s and still expands independent branches', (reason, crafts, processing) => {
    const other = crafting(6, [item(6, 1)], [item(7, 3)])
    const plan = recipePlan([a, b, ...crafts, other], processing)(new Map([...payment, [6, 2n]]), bag)
    expect(plan.unresolved).toEqual([{ item: 4, needed: 8n, bag: 1n, shortage: 7n, reason }])
    expect(plan.materials).toEqual([{ item: 7, needed: 6n, bag: 0n, shortage: 6n }])
  })

  it('ignores non-item outputs and handles long paths without recursive calls', () => {
    const chain = Array.from({ length: 4096 }, (_, i) => crafting(i + 1, [item(i + 1, 1)], [item(i + 2, 1)]))
    chain.push(crafting(5000, [item(1, 1, Kind.QUEST_ITEM)], [item(8, 7)]))
    const plan = recipePlan(chain, [])(payment, new Map())
    expect(plan.materials[0]).toMatchObject({ item: 4097, shortage: 5n })
  })
})
