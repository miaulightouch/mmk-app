import { describe, expect, it } from 'vitest'
import { TURN_MAX_MS, frameMs, turnAt, turnMs, turnTo } from '../heading'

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

describe('frameMs', () => {
  it('is the time between two frames at each rate', () => {
    expect(frameMs('10')).toBe(100)
    expect(frameMs('15')).toBeCloseTo(66.667, 3)
    expect(frameMs('30')).toBeCloseTo(33.333, 3)
    expect(frameMs('60')).toBeCloseTo(16.667, 3)
  })
})

describe('turnAt', () => {
  const t = { from: 0, to: 100, at: 1000, ms: 100 }
  it('starts where the turn starts', () => {
    expect(turnAt(t, 1000, 25)).toBe(0)
  })
  it('moves only once a frame: between frames it stays where the last one put it', () => {
    expect(turnAt(t, 1023, 25)).toBe(0)
    expect(turnAt(t, 1025, 25)).toBe(25)
    expect(turnAt(t, 1048, 25)).toBe(25)
    expect(turnAt(t, 1050, 25)).toBe(50)
  })
  it('draws a frame whose timer fires a little early (rounded to the millisecond)', () => {
    expect(turnAt(t, 1000 + 33, 100 / 3)).toBeCloseTo(100 / 3, 9)
  })
  it('ends where the turn ends, and stays there', () => {
    expect(turnAt(t, 1100, 25)).toBe(100)
    expect(turnAt(t, 5000, 25)).toBe(100)
    // Frames that do not end on the turn's end: past it, the wedge is at the end, never beyond it or short of it.
    expect(turnAt(t, 1110, 30)).toBe(100)
    expect(turnAt(t, 1130, 30)).toBe(100)
  })
  it('jumps for a turn of no time (the first heading)', () => {
    expect(turnAt({ ...t, ms: 0 }, 1000, 25)).toBe(100)
  })
  it('turns back as well as forward', () => {
    expect(turnAt({ from: 10, to: -20, at: 0, ms: 30 }, 10, 10)).toBe(0)
  })
  it('takes more steps at a higher rate', () => {
    const steps = (frame: number) => new Set(Array.from({ length: 101 }, (_, i) => turnAt(t, 1000 + i, frame))).size
    expect(steps(100 / 3)).toBeLessThan(steps(100 / 6))
  })
})
