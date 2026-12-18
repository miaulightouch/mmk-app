import {
  RecipeItemKind, type CraftingRecipe, type ProcessingRecipe, type RecipeItem,
} from '../proto/gen/mmk_pb'

type Recipe = {
  kind: 'crafting' | 'processing'
  key: string
  output: bigint
  inputs: Map<number, bigint>
}
type Reason = 'multiple' | 'unsupported' | 'cycle'
type Demand = { item: number, needed: bigint, bag: bigint, shortage: bigint }

export function itemKey(key: string) {
  return /^[1-9]\d{0,9}$/.test(key) && Number(key) <= 0xffff_ffff
}

function validAmount(value?: number): value is number {
  return value !== undefined && Number.isInteger(value) && value > 0 && value <= 0xffff_ffff
}

function ordinary(item: RecipeItem) {
  return item.kind === RecipeItemKind.ITEM && itemKey(item.key)
}

function add(totals: Map<number, bigint>, item: number, quantity: bigint) {
  totals.set(item, (totals.get(item) ?? 0n) + quantity)
}

// Iterative Kosaraju. Reverse finishing order visits every parent before its
// inputs outside cycles. Stop at the cycle itself, never at a shared child.
function orderRecipes(recipes: Map<number, Recipe | Reason>) {
  const parents = new Map<number, number[]>()
  for (const [id, recipe] of recipes) {
    if (typeof recipe === 'string') continue
    for (const input of recipe.inputs.keys()) {
      const list = parents.get(input) ?? []
      list.push(id)
      parents.set(input, list)
    }
  }
  const order: number[] = []
  const visited = new Set<number>()
  for (const root of recipes.keys()) {
    const stack = [root]
    while (stack.length) {
      // Keys are positive. A negative entry marks the end of a visit.
      const id = stack.pop()!
      if (id < 0) { order.push(-id); continue }
      if (visited.has(id)) continue
      visited.add(id)
      stack.push(-id)
      const recipe = recipes.get(id)
      if (recipe && typeof recipe !== 'string') {
        for (const input of recipe.inputs.keys()) stack.push(input)
      }
    }
  }
  order.reverse()
  for (const root of order) {
    if (!visited.delete(root)) continue
    const component = [root]
    for (const id of component) {
      for (const parent of parents.get(id) ?? []) {
        if (visited.delete(parent)) component.push(parent)
      }
    }
    if (component.length > 1 || parents.get(root)?.includes(root)) {
      for (const id of component) recipes.set(id, 'cycle')
    }
  }
  return order
}

// Compile once per pair of complete catalogs. Additional rewards do not
// provide a guaranteed yield or a candidate route to an ordinary item.
export function recipePlan(crafting: Iterable<CraftingRecipe>, processing: Iterable<ProcessingRecipe>) {
  const recipes = new Map<number, Recipe | Reason>()
  function register(kind: Recipe['kind'], key: string, products: RecipeItem[], materials: RecipeItem[]) {
    const inputs = new Map<number, bigint>()
    let supported = materials.length > 0
    for (const input of materials) {
      if (!ordinary(input) || !validAmount(input.quantity)) {
        supported = false
        break
      }
      add(inputs, Number(input.key), BigInt(input.quantity))
    }
    const candidates = new Set(products.filter(ordinary).map(p => Number(p.key)))
    const quantity = products.length === 1 ? products[0]?.quantity : undefined
    for (const id of candidates) {
      if (recipes.has(id)) recipes.set(id, 'multiple')
      else if (!supported || !validAmount(quantity)) recipes.set(id, 'unsupported')
      else recipes.set(id, { kind, key, output: BigInt(quantity), inputs })
    }
  }
  for (const row of crafting) register('crafting', row.key, row.products, row.materials)
  for (const row of processing) register('processing', row.key, row.product ? [row.product] : [], row.materials)
  const order = orderRecipes(recipes)

  return (payments: ReadonlyMap<number, bigint>, stock: ReadonlyMap<number, bigint>) => {
    const totals = new Map(payments)
    const materials: Demand[] = []
    const steps: (Demand & Recipe & { batches: bigint })[] = []
    const unresolved: (Demand & { reason: Reason })[] = []
    for (const item of order) {
      const needed = totals.get(item)
      const recipe = recipes.get(item)
      if (!needed || !recipe) continue
      totals.delete(item)
      const bag = stock.get(item) ?? 0n
      const shortage = needed - bag
      if (shortage <= 0n) continue
      const demand = { item, needed, bag, shortage }
      if (typeof recipe === 'string') {
        unresolved.push({ ...demand, reason: recipe })
        continue
      }
      const batches = (shortage + recipe.output - 1n) / recipe.output
      steps.push({ ...demand, ...recipe, batches })
      for (const [input, amount] of recipe.inputs) add(totals, input, batches * amount)
    }
    // Includes payment items that never occurred in either recipe catalog.
    for (const [item, needed] of totals) {
      const bag = stock.get(item) ?? 0n
      if (needed > bag) materials.push({ item, needed, bag, shortage: needed - bag })
    }
    return { materials, steps, unresolved }
  }
}
