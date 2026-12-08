import { describe, expect, it } from 'vitest'
import { MIN_SPAN, panValues, panView, timeAxis, valueAxis, zoomValues, zoomView } from '@/lib/chart/view'

describe('time view', () => {
  it('zooms around a second, within the fight', () => {
    expect(zoomView(null, 100, 2, 50)).toEqual([25, 75])
    expect(zoomView(null, 100, 2, 0)).toEqual([0, 50])
    expect(zoomView([0, 50], 100, 0.5, 0)).toBeNull()
    expect(zoomView(null, 100, 1000, 10)).toEqual([10 - (10 / 100) * MIN_SPAN, 10 - (10 / 100) * MIN_SPAN + MIN_SPAN])
  })
  it('moves along, never past the ends', () => {
    expect(panView([10, 20], 100, 5)).toEqual([15, 25])
    expect(panView([10, 20], 100, -50)).toEqual([0, 10])
    expect(panView([10, 20], 100, 500)).toEqual([90, 100])
    expect(panView(null, 100, 5)).toBeNull()
  })
  it('keeps a view wider than the fight at its start', () => {
    // 15 s shown of a fight 10 s long: zooming out to 30 s, and in around second 5.
    expect(zoomView([0, 15], 10, 0.5, 5, 60)).toEqual([0, 30])
    expect(zoomView([0, 15], 10, 0.1, 5, 60)).toEqual([0, 60])
    expect(zoomView([0, 15], 10, 3, 6, 60)).toEqual([4, 9])
    expect(panView([0, 15], 10, 5)).toEqual([0, 15])
  })
  it('maps seconds to px and back', () => {
    const a = timeAxis([10, 20], 100, 50, 150)
    expect([a.X(10), a.X(20), a.T(100)]).toEqual([50, 150, 15])
  })
})

describe('value view', () => {
  it('zooms around a value, within 0..top', () => {
    expect(zoomValues(null, 100, 2, 50)).toEqual([25, 75])
    expect(zoomValues(null, 100, 2, 0)).toEqual([0, 50])
    expect(zoomValues([0, 50], 100, 0.5, 0)).toBeNull()
    expect(zoomValues([0, 50], 100, 0.25, 0)).toBeNull()
    expect(zoomValues(null, 100, 1e6, 100)).toEqual([99.9, 100])
  })
  it('moves up and down, never past the ends', () => {
    expect(panValues([10, 20], 100, 5)).toEqual([15, 25])
    expect(panValues([10, 20], 100, -50)).toEqual([0, 10])
    expect(panValues([10, 20], 100, 500)).toEqual([90, 100])
    expect(panValues(null, 100, 5)).toBeNull()
  })
  it('maps values to px and back', () => {
    const a = valueAxis(10, 20, 0, 100)
    expect([a.Y(10), a.Y(20), a.V(50)]).toEqual([100, 0, 15])
  })
})
