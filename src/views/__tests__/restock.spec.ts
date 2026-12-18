import { describe, expect, it } from 'vitest'
import { create, fromBinary } from '@bufbuild/protobuf'
import { PersonalProgressSchema, Region, ShopProductSchema, SourceStartedSchema } from '../../proto/gen/mmk_pb'
import { nextRestockMs, purchaseIndex, purchasesLeft } from '../restock'

describe.each([
  [Region.TW, 480, 1797804000000n, 1797890400000n, 1798408800000n],
  [Region.JP, 540, 1797800400000n, 1797886800000n, 1798405200000n],
] as const)('regional shop %i', (region, minutes, monday, tuesday, nextMonday) => {
  const next = (restockCycle: string, at: bigint) =>
    nextRestockMs({ restockCycle, restockUtcOffsetMinutes: minutes }, region, at)

  it('uses a strict next instant for both cycles, including a Monday reset', () => {
    for (const [cycle, boundary] of [['Weekly', nextMonday], ['Daily', tuesday]] as const) {
      expect(next(cycle, monday - 1n)).toBe(monday)
      expect(next(cycle, monday)).toBe(boundary)
      expect(next(cycle, monday + 1n)).toBe(boundary)
    }
    expect(next('Weekly', tuesday)).toBe(nextMonday)
  })

  it('crosses months, leap days and years in the client zone', () => {
    const local = (date: string) => BigInt(Date.parse(date + 'T06:00:00+0' + minutes / 60 + ':00'))
    for (const [day, tomorrow, nextWeek] of [
      ['2026-12-31', '2027-01-01', '2027-01-04'],
      ['2028-02-29', '2028-03-01', '2028-03-06'],
    ] as const) {
      expect(next('Daily', local(day))).toBe(local(tomorrow))
      expect(next('Weekly', local(day))).toBe(local(nextWeek))
    }
  })

  it('rejects unknown versions, incomplete schedules, invalid clocks and cross-region data', () => {
    for (const at of [0n, -1n, 946684799999n, 4102444800000n, 1n << 62n]) {
      expect(next('Daily', at)).toBeUndefined()
    }
    expect(next('None', monday)).toBeUndefined()
    expect(next('Monthly', monday)).toBeUndefined()
    for (const restockCycle of ['Daily', 'Weekly', 'None']) {
      expect(nextRestockMs({ restockCycle }, region, monday)).toBeUndefined()
      expect(nextRestockMs({ restockCycle, restockUtcOffsetMinutes: minutes === 480 ? 540 : 480 }, region, monday)).toBeUndefined()
    }
    expect(nextRestockMs({ restockCycle: 'None', restockUtcOffsetMinutes: 0 }, region, 0n)).toBeNull()
    expect(nextRestockMs({ restockCycle: 'Weekly', restockUtcOffsetMinutes: 0 }, region, monday)).toBeUndefined()
  })
})

it('decodes a legacy source separately from both recording and live start markers', () => {
  const read = (...bytes: number[]) => fromBinary(SourceStartedSchema, Uint8Array.from(bytes)).liveCapture
  expect(read(8, 1)).toBeUndefined()
  expect(read(8, 1, 16, 0)).toBe(false)
  expect(read(8, 1, 16, 1)).toBe(true)
})

describe.each([
  [Region.TW, 480, 1797804000000n],
  [Region.JP, 540, 1797800400000n],
] as const)('personal limits %i', (region, minutes, monday) => {
  const item = { key: '4294967295', tabKey: '7', limitScope: 'Account', purchaseLimit: 5,
    restockCycle: 'Daily', restockUtcOffsetMinutes: minutes }
  const row = { key: -1n, timeRaw: monday, count: 3n }
  const history = { shops: [row], manualTabsComplete: true, purchasesComplete: true }
  const left = (product = {}, progress = {}, now: bigint = monday) =>
    purchasesLeft(create(ShopProductSchema, { ...item, ...product }),
      purchaseIndex(create(PersonalProgressSchema, { ...history, ...progress })), region, now)

  it.each(['Daily', 'Weekly'])('includes the first millisecond of the %s period', restockCycle => {
    const previous = { shops: [{ ...row, timeRaw: monday - 1n }] }
    const future = { shops: [{ ...row, timeRaw: monday + 1n }] }
    expect(left({ restockCycle }, previous, monday - 1n)).toBe(2)
    expect(left({ restockCycle }, previous)).toBe(5)
    expect(left({ restockCycle })).toBe(2)
    expect(left({ restockCycle }, future)).toBe('ahead')
    expect(left({ restockCycle }, future, monday + 1n)).toBe(2)
  })
  it('never rolls non-restocking limits or assumes missing history is unused', () => {
    const fixed = { restockCycle: 'None', restockUtcOffsetMinutes: 0, limitScope: 'Character' }
    expect(left(fixed, { manualTabsComplete: false }, monday + 864000000n)).toBe(2)
    expect(left(fixed, { shops: [{ ...row, count: 5n }] })).toBe(0)
    expect(left(fixed, { shops: [] })).toBe('noPurchase')
    expect(left({ limitScope: 'None', purchaseLimit: 0 }, { shops: [] })).toBe('unlimited')
    expect(left({}, { manualTabs: [8] })).toBe(2)
    expect(left({}, { manualTabs: [7, 9] })).toBe('manualOverride')
  })
  it('requires a valid catalog, clock, unique matching history and complete manual projection', () => {
    for (const bad of [{ key: '0' }, { tabKey: '4294967296' }, { purchaseLimit: 0 }, { limitScope: 'Global' },
      { limitScope: 'None' }, { restockUtcOffsetMinutes: 0 }, { restockCycle: 'Unknown' }]) {
      expect(left(bad)).toBeTypeOf('string')
    }
    for (const bad of [{ count: 0n }, { count: -1n }, { count: 6n }, { timeRaw: undefined },
      { count: undefined }, { timeRaw: 0n }, { key: 8589934591n }]) {
      expect(left({}, { shops: [{ ...row, ...bad }] })).toBeTypeOf('string')
    }
    for (const bad of [{ shops: [row, row] }, { manualTabs: [0] }, { manualTabs: [2, 2] },
      { manualTabsComplete: false }, { manualTabsComplete: undefined },
      { purchasesComplete: false }, { purchasesComplete: undefined }]) {
      expect(left({}, bad)).toBeTypeOf('string')
    }
    expect(left({}, {}, 0n)).toBeTypeOf('string')
  })
})
