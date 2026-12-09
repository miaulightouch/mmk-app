import { describe, expect, it } from 'vitest'
import { byRegion, moveRegion, moveShop, nextReset, shopStock, sortShops } from '@/lib/barter'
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
const now = 100 * DAY + 3600
const told = (barter: { product: number; lastBuy: number; count: number }[]) => ({
  dailyReset: 101 * DAY,
  weeklyReset: 105 * DAY,
  records: { barter } as never,
})

describe('nextReset', () => {
  it('is the one told when it is coming, else the next one it leads to', () => {
    expect(nextReset(200, 100, 150)).toBe(200)
    expect(nextReset(100, 100, 250)).toBe(300)
    expect(nextReset(0, 100, 250)).toBe(0)
  })
})

describe('shopStock', () => {
  it('counts an account product by the character that bought it last, a character product by its own', () => {
    const s = shop('daily', [product(1, 5, { scope: 'account' }), product(2, 5)])
    const a = told([
      { product: 1, lastBuy: 100 * DAY + 10, count: 2 },
      { product: 2, lastBuy: 100 * DAY + 10, count: 2 },
    ])
    const b = told([
      { product: 1, lastBuy: 100 * DAY + 500, count: 4 },
      { product: 2, lastBuy: 100 * DAY + 500, count: 4 },
    ])
    expect(shopStock(a, s, now, undefined, [a, b]).rows.map((x) => x.left)).toEqual([1, 3])
    // Alone, as before.
    expect(shopStock(a, s, now).rows.map((x) => x.left)).toEqual([3, 3])
  })
  it('counts only what was bought in this cycle', () => {
    const s = shop('daily', [product(1, 2), product(2, 1), product(3, 0)])
    const r = shopStock(
      told([
        { product: 1, lastBuy: 100 * DAY + 10, count: 1 },
        { product: 2, lastBuy: 99 * DAY, count: 1 },
      ]),
      s,
      now,
    )
    expect(r.rows.map((x) => x.left)).toEqual([1, 1, 1])
    expect(r.reset).toBe(101 * DAY)
  })
  it('uses the weekly reset for a weekly shop, and leaves out products not on sale', () => {
    const s = shop('weekly', [product(1, 1), product(2, 1, { end: 5 }), product(3, 1, { start: now + 10 })])
    const r = shopStock(told([{ product: 1, lastBuy: 99 * DAY, count: 1 }]), s, now, new Set([1, 2, 3]))
    expect(r.rows.map((x) => [x.key, x.left])).toEqual([[1, 0]])
    expect(r.reset).toBe(105 * DAY)
  })
  it('keeps to the products asked for', () => {
    const s = shop('daily', [product(1, 1), product(2, 1)])
    expect(shopStock(told([]), s, now, new Set([2])).rows.map((x) => x.key)).toEqual([2])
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
