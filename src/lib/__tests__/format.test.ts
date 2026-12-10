import { afterEach, describe, expect, it } from 'vitest'
import { compact, dur, fmt, pct, rankCount, rate, units } from '@/lib/format'

afterEach(() => {
  units.value = 'cjk'
})

describe('format', () => {
  it('groups digits', () => {
    expect(fmt(1234567.4)).toBe('1,234,567')
  })

  it('shortens large numbers with 萬 and 億', () => {
    expect(compact(9999)).toBe('9,999')
    expect(compact(12345)).toBe('1.2萬')
    expect(compact(1234567)).toBe('123萬')
    expect(compact(2.5e8)).toBe('2.50億')
  })

  it('shortens large numbers with K, M and B', () => {
    units.value = 'en'
    expect(compact(9999)).toBe('9,999')
    expect(compact(12345)).toBe('12.3K')
    expect(compact(1.5e6)).toBe('1.50M')
    expect(compact(3e9)).toBe('3.00B')
  })

  it('keeps rates whole below a million', () => {
    expect(rate(999999)).toBe('999,999')
    expect(rate(1.5e6)).toBe('150.0萬')
    expect(rate(2e7)).toBe('2000萬')
    units.value = 'en'
    expect(rate(999999)).toBe('999,999')
    expect(rate(1.5e6)).toBe('1.50M')
  })

  it('writes durations and shares', () => {
    expect(dur(125.4)).toBe('2:05')
    expect(dur(-3)).toBe('0:00')
    expect(pct(0.1234)).toBe('12.3%')
  })
})

describe('rankCount', () => {
  it('tells how many when all are listed', () => {
    expect(rankCount(3, 3, 3)).toBe('3 名')
    expect(rankCount(0, 0, 0)).toBe('')
  })

  it('tells both when only the top ones are listed', () => {
    expect(rankCount(32, 32, 37)).toBe('37 名・列出前 32')
  })

  it('tells the rows shown when some of those listed are left out (pets hidden)', () => {
    expect(rankCount(21, 32, 37)).toBe('21 名')
  })
})
