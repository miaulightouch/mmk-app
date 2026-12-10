// The barter shops' stock as the page shows it. What is left of each product in the cycle now running the app works
// out by the game's rules (src-tauri/src/rules.rs, `ShopStock`); here it gets the products' names and prices, and
// what the products still to buy cost against what is held.
import type {
  BarterProduct,
  BarterShop,
  InventoryState,
  ItemStockState,
  ShopStock as ShopNow,
} from '@/types'

export type BarterRow = {
  key: number
  /** What is got, with how many. */
  item: string
  itemIcon: string
  amount: number
  price: number
  priceItem: string
  priceIcon: string
  scope: BarterProduct['scope']
  /** What is paid, as in `BarterProduct`: an item's key, or a money's (1-based) row; 0 for the other. */
  priceKey: number
  priceMoney: number
  conditional: boolean
  limit: number
  /** Times it can still be bought this cycle (1 if no limit is set: nothing to count; null: not known, the shop's
   * cycle not being known). */
  left: number | null
}

/** A shop and the products of it that are followed, with what is left of each. */
export type ShopStock = {
  shop: BarterShop
  rows: BarterRow[]
  /** When the cycle ends (Unix seconds; 0: not known). */
  reset: number
}

/** `stock` (one shop's, as it stands) with its products' names and prices, of `shop`; those in `only` if given. */
export function shopView(stock: ShopNow, shop: BarterShop, only?: ReadonlySet<number>): ShopStock {
  const products = new Map(shop.products.map((p) => [p.key, p]))
  const rows = stock.rows
    .filter((x) => !only || only.has(x.key))
    .flatMap((x): BarterRow[] => {
      const p = products.get(x.key)
      if (!p) return []
      return [
        {
          key: p.key,
          item: p.item,
          itemIcon: p.itemIcon,
          amount: p.amount,
          price: p.price,
          priceItem: p.priceItem,
          priceIcon: p.priceIcon,
          scope: p.scope,
          priceKey: p.priceKey,
          priceMoney: p.priceMoney,
          conditional: p.conditional,
          limit: p.limit,
          left: x.left,
        },
      ]
    })
  return { shop, rows, reset: stock.reset }
}

/** `list` with the shops named in `order` first, in that order; the others after, as they were. */
export function sortShops<T extends { key: number }>(list: T[], order: readonly number[]): T[] {
  const at = (k: number) => {
    const i = order.indexOf(k)
    return i < 0 ? order.length : i
  }
  return list
    .map((x, i) => ({ x, i }))
    .sort((a, b) => at(a.x.key) - at(b.x.key) || a.i - b.i)
    .map((v) => v.x)
}

/** The order to keep after moving `key` to where `before` is (`null`: to the end) among `shown`. */
export function moveShop(
  order: readonly number[],
  shown: readonly number[],
  key: number,
  before: number | null,
): number[] {
  const rest = shown.filter((k) => k !== key)
  const at = before === null ? rest.length : rest.indexOf(before)
  rest.splice(at < 0 ? rest.length : at, 0, key)
  return [...rest, ...order.filter((k) => !shown.includes(k))]
}

/** The order to keep after moving the area at `from` one place (`by`) among `groups` (each the keys of its shops):
    its shops move together, and keep their order inside. */
export function moveRegion(
  order: readonly number[],
  groups: readonly (readonly number[])[],
  from: number,
  by: -1 | 1,
): number[] {
  const at = from + by
  if (at < 0 || at >= groups.length) return [...order]
  const next = [...groups]
  next.splice(at, 0, next.splice(from, 1)[0]!)
  const shown = next.flat()
  return [...shown, ...order.filter((k) => !shown.includes(k))]
}

export type RegionGroup<T> = { region: string; regionKey: string; items: T[] }

/** `list` in groups by the area of each shop, the areas in the order they first show in `list`; shops of no known
    area last. */
export function byRegion<T extends { region: string; regionKey: string }>(list: T[]): RegionGroup<T>[] {
  const groups: RegionGroup<T>[] = []
  for (const x of list) {
    let g = groups.find((v) => v.regionKey === x.regionKey)
    if (!g) groups.push((g = { region: x.region, regionKey: x.regionKey, items: [] }))
    g.items.push(x)
  }
  return [...groups.filter((g) => g.regionKey), ...groups.filter((g) => !g.regionKey)]
}

/** What is wanted for the products still to buy, against what is held. */
export type Need = {
  /** `item:<key>` or `money:<row>`: a stable name for the row (the player's order keeps it). */
  id: string
  /** What is paid: an item, or a money. */
  kind: 'item' | 'money'
  /** The item's key, or the money's number. */
  key: number
  name: string
  icon: string
  /** All that is needed for every purchase still to make. */
  need: number
  /** Held in the bag, in the storages, and of money in the wallet; `null`: the amount held is not known. */
  bag: number | null
  storage: number | null
  /** What is lacking (0: enough; `null`: not known). */
  missing: number | null
}

/**
 * How many of an item are held: in the bag, and in the storages (the account's and the character's together). Whether
 * what is in a storage can be used where it is wanted is not known (INFERRED: the app counts it, and shows both).
 */
export function heldOf(inventory: InventoryState | null | undefined, key: number): { bag: number; storage: number } {
  return heldItem(inventory?.items.find((x) => x.key === key))
}

/** The inventory's items by key: built once, for looking many of them up (see `heldIn`). */
export function itemIndex(inventory: InventoryState | null | undefined): Map<number, ItemStockState> {
  return new Map(inventory?.items.map((x) => [x.key, x]))
}

/** `heldOf`, from an `itemIndex`. */
export function heldIn(index: Map<number, ItemStockState>, key: number): { bag: number; storage: number } {
  return heldItem(index.get(key))
}

function heldItem(it: ItemStockState | undefined): { bag: number; storage: number } {
  return { bag: it?.bag ?? 0, storage: (it?.accountStorage ?? 0) + (it?.characterStorage ?? 0) }
}

/** What the products in `stocks` still to buy cost, by what is paid, against `inventory` (an item not in it is held
    none; a money not in its wallet is not known). The ones with something lacking, or not known, come first. */
export function needs(stocks: ShopStock[], inventory: InventoryState | null | undefined): Need[] {
  const all = new Map<string, Need>()
  for (const { rows } of stocks) {
    for (const r of rows) {
      // Not known what is left (the shop's cycle not known): all it can be bought, at most (the row shows it as
      // not known).
      const times = r.limit > 0 ? (r.left ?? r.limit) : 1
      if (times <= 0 || r.price <= 0 || (!r.priceKey && !r.priceMoney)) continue
      const kind = r.priceKey ? 'item' : 'money'
      const key = r.priceKey || r.priceMoney
      const id = `${kind}:${key}`
      const n = all.get(id) ?? {
        id,
        kind,
        key,
        name: r.priceItem,
        icon: r.priceIcon,
        need: 0,
        bag: null,
        storage: null,
        missing: null,
      }
      n.need += r.price * times
      all.set(id, n)
    }
  }
  const items = itemIndex(inventory)
  for (const n of all.values()) {
    if (!inventory) continue
    if (n.kind === 'item') {
      const h = heldIn(items, n.key)
      n.bag = h.bag
      n.storage = h.storage
    } else {
      const w = inventory.wallet.find((x) => x.money === n.key)
      if (w) n.bag = w.amount
      n.storage = w ? 0 : null
    }
    if (n.bag !== null && n.storage !== null) n.missing = Math.max(n.need - n.bag - n.storage, 0)
  }
  const rank = (n: Need) => (n.missing === null ? 1 : n.missing > 0 ? 0 : 2)
  return [...all.values()].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name))
}
