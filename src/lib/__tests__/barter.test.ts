import { describe, expect, it } from 'vitest'
import { byRegion, moveRegion, moveShop, needs, shopView, sortShops } from '@/lib/barter'
import type { BarterProduct, BarterShop } from '@/types'

const DAY = 86400
const product = (key: number, limit: number, extra: Partial<BarterProduct> = {}): BarterProduct => ({
  key,
  item: `i${key}`,
  itemIcon: '',
  amount: 1,
  price: 1,
  priceItem: 'p',
  priceIcon: '',
  priceKey: 0,
  priceMoney: 0,
  limit,
  scope: 'character',
  start: 0,
  end: 0,
  conditional: false,
  ...extra,
})
const shop = (cycle: 'daily' | 'weekly', products: BarterProduct[]): BarterShop => ({
  key: 1,
  npc: 'n',
  name: 's',
  cycle,
  region: 'r',
  regionKey: 'r',
  npcIcon: '',
  products,
})
describe('shopView', () => {
  // What is left, as the app works it out (src-tauri/src/rules.rs, where the rules are tested).
  const s = shop('daily', [product(1, 5, { scope: 'account' }), product(2, 5), product(3, 0)])
  const stock = { shop: 1, rows: [{ key: 1, left: 1 }, { key: 2, left: null }, { key: 3, left: 1 }], reset: 101 * DAY }
  it("puts each product's name and price beside what is left, keeping to those asked for", () => {
    const v = shopView(stock, s, new Set([1, 2]))
    expect(v.rows.map((x) => [x.key, x.item, x.limit, x.left, x.scope])).toEqual([
      [1, 'i1', 5, 1, 'account'],
      [2, 'i2', 5, null, 'character'],
    ])
    expect(v.reset).toBe(101 * DAY)
    expect(shopView(stock, s).rows.map((x) => x.key)).toEqual([1, 2, 3])
  })
  it('leaves out a product the shop does not hold', () => {
    expect(shopView({ ...stock, rows: [{ key: 9, left: 1 }] }, s).rows).toEqual([])
  })
  it('needs, for one whose amount left is not known, all it can be bought', () => {
    const paid = shop('daily', [product(2, 5, { price: 3, priceKey: 7 })])
    const v = shopView({ shop: 1, rows: [{ key: 2, left: null }], reset: 0 }, paid)
    expect(needs([v], null).map((n) => [n.key, n.need])).toEqual([[7, 15]])
  })
})

describe('order and areas', () => {
  it('puts the named shops first, the others after as they were', () => {
    const l = [{ key: 1 }, { key: 2 }, { key: 3 }, { key: 4 }]
    expect(sortShops(l, [3, 1]).map((x) => x.key)).toEqual([3, 1, 2, 4])
  })
  it('moves a shop before another, or to the end, keeping the order of those not shown', () => {
    expect(moveShop([1, 2, 3, 9], [1, 2, 3], 3, 1)).toEqual([3, 1, 2, 9])
    expect(moveShop([1, 2, 3], [1, 2, 3], 1, null)).toEqual([2, 3, 1])
  })
  it('groups by area in the order they first show, the unknown one last', () => {
    const l = [
      { region: '', regionKey: '' },
      { region: 'B', regionKey: 'b' },
      { region: 'A', regionKey: 'a' },
      { region: 'B', regionKey: 'b' },
    ]
    const g = byRegion(l)
    expect(g.map((x) => [x.regionKey, x.items.length])).toEqual([
      ['b', 2],
      ['a', 1],
      ['', 1],
    ])
  })

  it('moves an area with its shops, and keeps the shops outside the view', () => {
    expect(moveRegion([1, 2, 3, 4, 9], [[1, 2], [3], [4]], 1, -1)).toEqual([3, 1, 2, 4, 9])
    expect(moveRegion([1, 2, 3], [[1, 2], [3]], 1, 1)).toEqual([1, 2, 3])
  })
})
