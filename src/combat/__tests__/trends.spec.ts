import { expect, it } from 'vitest'
import { intervals, buckets, createAliases } from '../trends'
import { first } from './fixture'

it('preserves exact boundaries and divides the last bin by its real duration', () => {
  const points = [0n, 99999999n, 100000000n, 250000000n].map((dt, i) => ({
    kind: 'hit' as const, tsNs: String(first + dt), damage: '10', hitId: String(i), skillId: null,
    playerInstanceId: '1', localInstanceId: null, ingestOrder: String(i),
  }))
  const end = first + 250000000n
  expect(buckets(points, first, end, 1).map(p => p.value)).toEqual([200,100,200])
  expect(buckets(points, first, end, 2).map(p => p.value)).toEqual([150,200])
  expect(buckets(points, first, end, 30).map(p => p.value)).toEqual([160])
  expect(buckets(points, first, first, 10)).toEqual([])
  expect(buckets([], first, end, 10)).toEqual([])
  expect(intervals).toHaveLength(30)
})

it('assigns distinct stable colors to ten instances regardless of display name or ranking order', () => {
  const aliases = createAliases()
  const actors = Array.from({ length: 10 }, (_, i) => aliases(String(i)))
  expect(new Set(actors.map(a => a.color)).size).toBe(10)
  expect(aliases('0')).toEqual(actors[0])
  expect(aliases('1').name).not.toBe(actors[0]!.name)
})
