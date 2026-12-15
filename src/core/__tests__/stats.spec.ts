import { describe, expect, it } from 'vitest'
import { percentiles, SeqTracker } from '../stats'

describe('percentiles', () => {
  it('uses the nearest rank over 1..100', () => {
    const samples = Array.from({ length: 100 }, (_, i) => i + 1)
    expect(percentiles(samples)).toEqual({ p50: 50, p99: 99, max: 100, n: 100 })
  })

  it('does not depend on the input order and leaves the input alone', () => {
    const samples = [5, 1, 4, 2, 3]
    expect(percentiles(samples)).toEqual({ p50: 3, p99: 5, max: 5, n: 5 })
    expect(samples).toEqual([5, 1, 4, 2, 3])
  })

  it('reports one sample as every percentile', () => {
    expect(percentiles([7])).toEqual({ p50: 7, p99: 7, max: 7, n: 1 })
  })

  it('returns n 0 and NaN for no samples', () => {
    const p = percentiles([])
    expect(p.n).toBe(0)
    expect([p.p50, p.p99, p.max].every(Number.isNaN)).toBe(true)
  })
})

describe('SeqTracker', () => {
  it('counts a gap as missing until it is filled, then as out of order', () => {
    const t = new SeqTracker()
    for (const s of [0n, 1n, 2n, 5n]) t.observe(s)
    expect(t.missing).toBe(2n)
    expect(t.outOfOrder).toBe(0)
    t.observe(4n)
    expect(t.missing).toBe(1n)
    expect(t.outOfOrder).toBe(1)
  })

  it('has nothing missing for an in-order run', () => {
    const t = new SeqTracker()
    for (let i = 0n; i < 50n; i++) t.observe(i)
    expect(t.missing).toBe(0n)
    expect(t.outOfOrder).toBe(0)
  })

  it('counts a lost leading seq as missing', () => {
    const t = new SeqTracker()
    t.observe(1n)
    expect(t.missing).toBe(1n)
  })

  it('does not count a repeated seq twice', () => {
    const t = new SeqTracker()
    for (const s of [0n, 1n, 1n, 2n]) t.observe(s)
    expect(t.missing).toBe(0n)
  })
})
