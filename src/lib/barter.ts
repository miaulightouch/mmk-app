// The barter shops' stock as it stands now. The game tells, for each product ever bought, how many times it was
// bought and when last; a purchase from before the cycle now running counts for nothing (the game does not
// zero them), so what is left is the limit less those of this cycle. The cycle's start is worked out from the
// character's reset time as the missions' (the shops' own is not known to be the same).
import type {
  BarterProduct,
  BarterPurchaseState,
  BarterShop,
  CharacterProgress,
  InventoryState,
  ItemStockState,
} from '@/types'

const DAY = 86400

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
  /** Times it can still be bought this cycle (`limit` if no limit is set: nothing to count). */
  left: number
}

/** A shop and the products of it that are followed, with what is left of each. */
export type ShopStock = {
  shop: BarterShop
  rows: BarterRow[]
  /** When the cycle ends (Unix seconds; 0: not known). */
  reset: number
}

/** The reset after `now` that `told` (one of the character's, past or coming) leads to. */
export function nextReset(told: number, period: number, now: number): number {
  if (told <= 0) return 0
  return told > now ? told : told + Math.ceil((now - told + 1) / period) * period
}

type Told = Pick<CharacterProgress, 'dailyReset' | 'weeklyReset' | 'records'>

/** The latest purchase of `product` among the characters (the account's: each character is told them all at login, but
    only when it logs in, so the one that bought last knows best). */
function latest(chars: readonly Told[], product: number): BarterPurchaseState | undefined {
  let best: BarterPurchaseState | undefined
  for (const c of chars)
    for (const p of c.records?.barter ?? [])
      if (
        p.product === product &&
        (!best || p.lastBuy > best.lastBuy || (p.lastBuy === best.lastBuy && p.count > best.count))
      )
        best = p
  return best
}

/** The products on sale at `now`, with what is left of them, for the character `c`; those in `only` if given.
    A product limited per account counts the purchases of all the characters `all`. */
export function shopStock(
  c: Told,
  shop: BarterShop,
  now: number,
  only?: ReadonlySet<number>,
  all: readonly Told[] = [c],
): ShopStock {
  const period = shop.cycle === 'weekly' ? 7 * DAY : DAY
  const reset = nextReset(shop.cycle === 'weekly' ? c.weeklyReset : c.dailyReset, period, now)
  const from = reset > 0 ? reset - period : 0
  const bought = new Map<number, BarterPurchaseState>((c.records?.barter ?? []).map((p) => [p.product, p]))
  const rows = shop.products
    .filter((p) => !only || only.has(p.key))
    .filter((p) => !(p.start > 0 && p.start > now) && !(p.end > 0 && p.end <= now))
    .map((p): BarterRow => {
      const b = p.scope === 'account' ? latest([c, ...all], p.key) : bought.get(p.key)
      const used = b && b.lastBuy >= from ? b.count : 0
      return {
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
        left: p.limit > 0 ? Math.max(p.limit - used, 0) : 1,
      }
    })
  return { shop, rows, reset }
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
      const times = r.limit > 0 ? r.left : 1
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
