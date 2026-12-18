import { describe, expect, it } from 'vitest'
import { fromBinary } from '@bufbuild/protobuf'
import { Region, SourceStartedSchema } from '../../proto/gen/mmk_pb'
import { nextRestockMs } from '../restock'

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
