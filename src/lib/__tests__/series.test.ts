import { describe, expect, it } from 'vitest'
import { at, critRate, scaleTop, skillUses, smooth, smoothPoints } from '@/lib/series'

describe('series', () => {
  it('smooths per-second rates over k points', () => {
    expect(smooth([10, 20, 30, 40], 2, 1)).toEqual([10, 15, 25, 35])
  })

  it('counts the first second as a whole one at finer steps', () => {
    // Two points a second: the first point alone is half a second's damage.
    expect(smooth([10, 20], 2, 2)).toEqual([10, 30])
  })

  it('gives the critical rate over the last k points, NaN without hits', () => {
    expect(
      critRate(
        [
          [2, 1],
          [0, 0],
          [4, 2],
        ],
        2,
      ),
    ).toEqual([0.5, 0.5, 0.5])
    expect(critRate([[0, 0]], 1)[0]).toBeNaN()
  })

  it('smooths over the window asked for, no finer than a point', () => {
    expect(smoothPoints(1, 0.1)).toBe(10)
    expect(smoothPoints(3, 0.5)).toBe(6)
    expect(smoothPoints(0.5, 0.25)).toBe(2)
    expect(smoothPoints(0.25, 0.25)).toBe(1)
    expect(smoothPoints(0.25, 0.1)).toBe(3)
    // Points wider than the window: one point, the same curve as a longer window of that many.
    expect(smoothPoints(0.5, 1)).toBe(1)
    expect(smoothPoints(0.25, 1)).toBe(1)
    // Not under the smallest the settings offer.
    expect(smoothPoints(0, 0.25)).toBe(1)
  })

  it('averages sub-second windows into a rate per second', () => {
    // 0.25 s points: 4 damage in a point is 16 a second; over two points (0.5 s) 4 + 0 is 8 a second.
    expect(smooth([4, 0, 0, 0], 1, 4)).toEqual([16, 0, 0, 0])
    expect(smooth([4, 0, 0, 0], 2, 4)).toEqual([8, 8, 0, 0])
  })

  it('takes the stages of a combo as one use', () => {
    const names: Record<number, string> = { 1: 'A', 2: 'A', 3: 'B' }
    expect(
      skillUses(
        [
          [0, 1],
          [1, 2],
          [3, 1],
          [3.2, 3],
        ],
        (s) => names[s]!,
      ),
    ).toEqual([
      { t: 0, name: 'A' },
      { t: 3, name: 'A' },
      { t: 3.2, name: 'B' },
    ])
  })

  it('writes times with tenths only at finer steps', () => {
    expect(at(65.37, 0.1)).toBe('1:05.3')
    expect(at(65.9, 1)).toBe('1:05')
  })
})
describe('scaleTop', () => {
  const lines = [
    [1, 2, 900, 3, 4],
    [5, 6, 7, 8, 9],
  ]
  const value = (l: number[], i: number) => l[i] ?? 0
  it('fits the points in view, not a spike outside it', () => {
    expect(scaleTop(lines, 3, () => 5, value)).toBeCloseTo(9 * 1.08)
    expect(scaleTop(lines, 0, () => 2, value)).toBeCloseTo(6 * 1.08)
  })
  it('takes a spike in view', () => {
    expect(scaleTop(lines, 1, () => 4, value)).toBeCloseTo(900 * 1.08)
  })
  it('lets each line end where its points do', () => {
    expect(scaleTop(lines, 0, (l) => (l === lines[0] ? 5 : 1), value)).toBeCloseTo(900 * 1.08)
  })
  it('is never under 1', () => {
    expect(scaleTop([[0, 0]], 0, () => 2, value)).toBe(1.08)
    expect(scaleTop([], 0, () => 0, value)).toBe(1.08)
  })
})
