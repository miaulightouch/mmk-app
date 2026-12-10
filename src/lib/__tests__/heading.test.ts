import { describe, expect, it } from 'vitest'
import { TURN_MAX_MS, turnMs, turnTo } from '../heading'

const deg = (d: number) => (d * Math.PI) / 180
const asDeg = (r: number) => Math.round(((r * 180) / Math.PI) * 1000) / 1000

describe('turnTo', () => {
  it('takes the first heading as it is', () => {
    expect(turnTo(null, deg(90))).toBe(deg(90))
  })
  it('goes forward across north: 350° to 10° is +20°, not -340°', () => {
    expect(asDeg(turnTo(deg(350), deg(10)))).toBe(370)
  })
  it('goes back across north: 10° to 350° is -20°', () => {
    expect(asDeg(turnTo(deg(10), deg(350)))).toBe(-10)
  })
  it('keeps turning the same way round after several turns', () => {
    let a: number | null = null
    for (const d of [300, 340, 20, 60, 100, 140, 180, 220, 260, 300, 340, 20]) a = turnTo(a, deg(d))
    expect(asDeg(a!)).toBe(740)
  })
  it('turns at most half a turn either way', () => {
    for (const from of [-720, -30, 0, 179, 350, 1000]) {
      for (const to of [0, 45, 179, 181, 270, 359]) {
        const d = turnTo(deg(from), deg(to)) - deg(from)
        expect(Math.abs(d)).toBeLessThanOrEqual(Math.PI + 1e-9)
        // Same way as `to`.
        const m = (((turnTo(deg(from), deg(to)) - deg(to)) % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI)
        expect(Math.min(m, 2 * Math.PI - m)).toBeLessThan(1e-9)
      }
    }
  })
  it('does not move for the same heading', () => {
    expect(turnTo(deg(720 + 30), deg(30))).toBeCloseTo(deg(750), 12)
  })
})

describe('turnMs', () => {
  it('draws the first heading at once', () => {
    expect(turnMs(null, 1000)).toBe(0)
  })
  it('takes the time since the last heading', () => {
    expect(turnMs(1000, 1150)).toBe(150)
  })
  it('takes at most TURN_MAX_MS', () => {
    expect(turnMs(1000, 5000)).toBe(TURN_MAX_MS)
  })
  it('never goes below zero', () => {
    expect(turnMs(1000, 900)).toBe(0)
  })
})
