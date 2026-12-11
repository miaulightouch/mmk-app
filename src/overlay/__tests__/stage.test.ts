import { describe, expect, it } from 'vitest'
import { DEFAULT_CONFIG } from '@/types'
import type { OverlayFrame } from '@/types'
import { PANELS, cornerAt, frameOf, inside, isOn, showsNow, zoomOf } from '../stage'

const frame = (f: Partial<OverlayFrame>): OverlayFrame => ({ ...DEFAULT_CONFIG.overlay.notice, ...f })

describe('a panel over the game', () => {
  it('is as big as its scale, and grows and shrinks with the drawing area against when it was placed', () => {
    expect(zoomOf(frame({ scale: 120 }), 900)).toBeCloseTo(1.2)
    expect(zoomOf(frame({ scale: 120, refH: 900 }), 900)).toBeCloseTo(1.2)
    expect(zoomOf(frame({ scale: 120, refH: 900 }), 450)).toBeCloseTo(0.6)
    expect(zoomOf(frame({ scale: 120, refH: 900 }), 1800)).toBeCloseTo(2.4)
    // A tiny or huge drawing area does not make it unreadable or wild.
    expect(zoomOf(frame({ scale: 100, refH: 900 }), 10)).toBe(0.3)
    expect(zoomOf(frame({ scale: 100, refH: 900 }), 9000)).toBe(4)
  })

  it('starts in its corner, and is kept inside the drawing area', () => {
    const stage = { w: 1600, h: 900 }
    const size = { w: 200, h: 100 }
    expect(cornerAt('topRight', stage, size)).toEqual({ x: 1384, y: 16 })
    expect(cornerAt('right', stage, size)).toEqual({ x: 1384, y: 150 })
    expect(cornerAt('left', stage, size)).toEqual({ x: 16, y: 400 })
    expect(cornerAt('bottomLeft', stage, size)).toEqual({ x: 16, y: 784 })
    expect(inside({ x: -50, y: 2000 }, stage, size)).toEqual({ x: 0, y: 800 })
    expect(inside({ x: 1500, y: -1 }, stage, size)).toEqual({ x: 1400, y: 0 })
    expect(inside({ x: 10, y: 20 }, stage, size)).toEqual({ x: 10, y: 20 })
  })

  it('has its settings: every panel, each its own', () => {
    const c = structuredClone(DEFAULT_CONFIG.overlay)
    c.minimap.on = true
    expect(PANELS.map((p) => p.widget)).toEqual(['notice', 'minimap', 'meter', 'altering'])
    expect(PANELS.map((p) => isOn(c, p.widget))).toEqual([true, true, false, false])
    for (const p of PANELS) {
      const f = frameOf(c, p.widget)
      f.scale = 77
      expect(p.widget === 'notice' ? c.notice.scale : c[p.widget].frame.scale).toBe(77)
    }
    // The notices are for the user wherever they are; the others show the game's view.
    expect(PANELS.filter((p) => !p.needsGame).map((p) => p.widget)).toEqual(['notice'])
  })
})

describe('which panels are shown now', () => {
  const panel = (w: string) => PANELS.find((p) => p.widget === w)!
  const config = (meter: Partial<typeof DEFAULT_CONFIG.overlay.meter>) => ({
    ...DEFAULT_CONFIG.overlay,
    meter: { ...DEFAULT_CONFIG.overlay.meter, on: true, frame: frame({ pinned: true }), ...meter },
  })
  const all = [
    { front: true, combat: true },
    { front: true, combat: false },
    { front: false, combat: true },
    { front: false, combat: false },
  ]

  it('shows the ranking set to show only in a fight only while the game is in front and a fight is going on', () => {
    const c = config({ combatOnly: true })
    expect(all.map((n) => showsNow(c, panel('meter'), n))).toEqual([true, false, false, false])
  })
  it('shows the ranking not so set whenever the game is in front', () => {
    const c = config({ combatOnly: false })
    expect(all.map((n) => showsNow(c, panel('meter'), n))).toEqual([true, true, false, false])
  })
  it('shows a ranking being placed (not pinned) whatever happens, so it can be placed', () => {
    const c = config({ combatOnly: true, frame: frame({ pinned: false }) })
    expect(all.every((n) => showsNow(c, panel('meter'), n))).toBe(true)
  })
  it('leaves the others alone: the notices always, the minimap by the game being in front only', () => {
    const c = {
      ...config({ combatOnly: true }),
      minimap: { ...DEFAULT_CONFIG.overlay.minimap, on: true, frame: frame({ pinned: true }) },
    }
    expect(all.map((n) => showsNow(c, panel('notice'), n))).toEqual([true, true, true, true])
    expect(all.map((n) => showsNow(c, panel('minimap'), n))).toEqual([true, true, false, false])
  })
  it('shows no panel the settings do not ask for', () => {
    expect(showsNow(config({ on: false }), panel('meter'), all[0]!)).toBe(false)
  })
})
