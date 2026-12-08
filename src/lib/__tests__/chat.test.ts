import { describe, expect, it } from 'vitest'
import { dayKey, dayRange, GAP_MS, join, nameHue, rows } from '@/lib/chat'
import type { ChatLine } from '@/types'

const at = (y: number, mo: number, d: number, h = 12, mi = 0) => new Date(y, mo - 1, d, h, mi).getTime()
const line = (id: number, timeMs: number, sender: string): ChatLine => ({ id: String(id), timeMs, sender, text: `t${id}` })

describe('guild chat rows', () => {
  it('puts a divider at each day and names a sender once for lines said in a row', () => {
    const r = rows([
      line(1, at(2026, 12, 6, 23, 50), 'A'),
      line(2, at(2026, 12, 6, 23, 51), 'A'),
      line(3, at(2026, 12, 6, 23, 52), 'B'),
      line(4, at(2026, 12, 7, 0, 5), 'B'),
      line(5, at(2026, 12, 7, 0, 5) + GAP_MS + 1, 'B'),
    ])
    expect(r.map((x) => (x.kind === 'day' ? x.key : `${x.line.id}${x.head ? '*' : ''}`))).toEqual([
      '2026-12-06',
      '1*',
      '2',
      '3*',
      '2026-12-07',
      '4*',
      '5*',
    ])
  })

  it('has no rows for no lines', () => expect(rows([])).toEqual([]))
})

describe('days', () => {
  it('give the span from their start to the next day’s', () => {
    expect(dayRange('2026-12-31')).toEqual([at(2026, 12, 31, 0), at(2027, 1, 1, 0)])
    expect(dayKey(at(2026, 1, 2, 23, 59))).toBe('2026-01-02')
    expect(dayRange('')).toBeNull()
    expect(dayRange('12/31')).toBeNull()
  })
})

describe('names and live lines', () => {
  it('colour a name the same every time', () => {
    expect(nameHue('依妲貝')).toBe(nameHue('依妲貝'))
    expect(nameHue('依妲貝')).toBeGreaterThanOrEqual(0)
    expect(nameHue('依妲貝')).toBeLessThan(360)
  })

  it('join only the lines not shown yet', () => {
    const a = [line(1, 1, 'A')]
    expect(join(a, [line(1, 1, 'A')])).toBe(a)
    expect(join(a, [line(1, 1, 'A'), line(2, 2, 'B')]).map((l) => l.id)).toEqual(['1', '2'])
  })
})
