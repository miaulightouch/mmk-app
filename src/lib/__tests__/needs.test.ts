import { describe, expect, it } from 'vitest'
import { needs, type BarterRow, type ShopStock } from '@/lib/barter'
import type { BarterShop, InventoryState } from '@/types'

const row = (key: number, price: number, left: number, limit: number, paid: Partial<BarterRow>): BarterRow => ({
  key,
  item: `i${key}`,
  itemIcon: '',
  amount: 1,
  price,
  priceItem: `p${paid.priceKey ?? paid.priceMoney}`,
  priceIcon: '',
  scope: 'character',
  priceKey: 0,
  priceMoney: 0,
  conditional: false,
  limit,
  left,
  ...paid,
})
const stock = (rows: BarterRow[]): ShopStock => ({ shop: {} as BarterShop, rows, reset: 0 })
const inv = (items: InventoryState['items'], wallet: InventoryState['wallet'] = []): InventoryState => ({
  items,
  wallet,
  socketables: [],
  equipment: [],
})

describe('needs', () => {
  it('adds up what the purchases still to make cost, by what is paid', () => {
    const r = needs(
      [stock([row(1, 3, 2, 2, { priceKey: 7 }), row(2, 4, 1, 1, { priceKey: 7 }), row(3, 9, 0, 1, { priceKey: 7 })])],
      inv([]),
    )
    expect(r).toHaveLength(1)
    expect(r[0]).toMatchObject({ id: 'item:7', need: 10, bag: 0, storage: 0, missing: 10 })
  })
  it('counts one purchase of a product with no limit', () => {
    const r = needs(
      [stock([row(1, 5, 1, 0, { priceKey: 7 })])],
      inv([{ key: 7, bag: 5, accountStorage: 0, characterStorage: 0 }]),
    )
    expect(r[0]).toMatchObject({ need: 5, missing: 0 })
  })
  it('holds the bag and both storages against it', () => {
    const r = needs(
      [stock([row(1, 10, 1, 1, { priceKey: 7 })])],
      inv([{ key: 7, bag: 4, accountStorage: 3, characterStorage: 2 }]),
    )
    expect(r[0]).toMatchObject({ bag: 4, storage: 5, missing: 1 })
  })
  it('reads money from the wallet, and does not know one that is not there', () => {
    const s = [stock([row(1, 2, 1, 1, { priceMoney: 15 }), row(2, 1, 1, 1, { priceMoney: 11 })])]
    const r = needs(s, inv([], [{ money: 15, amount: 1 }]))
    expect(r.find((n) => n.id === 'money:15')).toMatchObject({ bag: 1, missing: 1 })
    expect(r.find((n) => n.id === 'money:11')).toMatchObject({ missing: null })
  })
  it('names what is paid by kind and key, not only in the id', () => {
    const s = [stock([row(1, 2, 1, 1, { priceKey: 7 }), row(2, 1, 1, 1, { priceMoney: 15 })])]
    const r = needs(s, inv([]))
    expect(r.find((n) => n.id === 'item:7')).toMatchObject({ kind: 'item', key: 7 })
    expect(r.find((n) => n.id === 'money:15')).toMatchObject({ kind: 'money', key: 15 })
  })
  it('says nothing is known before the inventory is told, and leaves out what is not paid in anything held', () => {
    const r = needs([stock([row(1, 2, 1, 1, { priceKey: 7 }), row(2, 2, 1, 1, {})])], null)
    expect(r).toHaveLength(1)
    expect(r[0]).toMatchObject({ bag: null, missing: null })
  })
  it('puts the lacking first, then the unknown, then the enough', () => {
    const s = [
      stock([row(1, 1, 1, 1, { priceKey: 1 }), row(2, 5, 1, 1, { priceKey: 2 }), row(3, 1, 1, 1, { priceMoney: 9 })]),
    ]
    const r = needs(s, inv([{ key: 1, bag: 9, accountStorage: 0, characterStorage: 0 }]))
    expect(r.map((n) => n.id)).toEqual(['item:2', 'money:9', 'item:1'])
  })
})
