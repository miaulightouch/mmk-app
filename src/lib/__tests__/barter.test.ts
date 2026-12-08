import { describe, expect, it } from 'vitest'
import { barterBoard, nextReset } from '@/lib/barter'
import type { BarterProduct, BarterShop, Records } from '@/types'

const product = (key: number, p: Partial<BarterProduct> = {}): BarterProduct => ({
  key,
  item: `物${key}`,
  amount: 1,
  price: 1,
  priceItem: '幣',
  limit: 2,
  scope: 'character',
  start: 0,
  end: 0,
  conditional: false,
  ...p,
})
const shop = (cycle: BarterShop['cycle'], products: BarterProduct[]): BarterShop => ({
  npc: '某人',
  name: '某店',
  cycle,
  products,
})
const char = (barter: Records['barter'], dailyReset = 1000 + 86400, weeklyReset = 1000 + 7 * 86400) =>
  ({ dailyReset, weeklyReset, records: { barter } as Records }) as Parameters<typeof barterBoard>[0]

describe('barterBoard', () => {
  const now = 1500
  it('counts what was bought in this cycle only', () => {
    const c = char([
      { product: 1, lastBuy: 1200, count: 1 },
      { product: 2, lastBuy: 500, count: 2 },
    ])
    const b = barterBoard(c, [shop('daily', [product(1), product(2)])], 'daily', now)
    expect(b.groups[0]!.rows.map((r) => r.left)).toEqual([1, 2])
    expect(b.open).toBe(2)
  })
  it('keeps the cycles apart and shows only the one asked', () => {
    const c = char([{ product: 1, lastBuy: 1200, count: 1 }])
    const b = barterBoard(c, [shop('daily', [product(1)]), shop('weekly', [product(2)])], 'weekly', now)
    expect(b.groups).toHaveLength(1)
    expect(b.groups[0]!.rows[0]!.key).toBe(2)
  })
  it('a product bought to its limit has nothing left', () => {
    const c = char([{ product: 1, lastBuy: 1200, count: 2 }])
    const b = barterBoard(c, [shop('daily', [product(1)])], 'daily', now)
    expect([b.open, b.total]).toEqual([0, 1])
  })
  it('leaves out products not on sale, and shops with none', () => {
    const b = barterBoard(
      char([]),
      [shop('daily', [product(1, { end: 1400 }), product(2, { start: 1600 })]), shop('daily', [product(3)])],
      'daily',
      now,
    )
    expect(b.groups).toHaveLength(1)
    expect(b.groups[0]!.rows.map((r) => r.key)).toEqual([3])
  })
  it('works without records or a reset time', () => {
    const b = barterBoard({ dailyReset: 0, weeklyReset: 0, records: null }, [shop('daily', [product(1)])], 'daily', now)
    expect([b.open, b.reset]).toEqual([1, 0])
  })
})

describe('nextReset', () => {
  it('goes on a period at a time past a reset', () => {
    expect(nextReset(100, 50, 120)).toBe(150)
    expect(nextReset(100, 50, 100)).toBe(150)
    expect(nextReset(200, 50, 120)).toBe(200)
    expect(nextReset(0, 50, 120)).toBe(0)
  })
})
