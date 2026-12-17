import { mount, enableAutoUnmount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import Timeline from '../Timeline.vue'
import { at, first, sample } from './fixture'

enableAutoUnmount(afterEach)
let frame: FrameRequestCallback
beforeEach(() => {
  vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => { frame = cb; return 1 })
  vi.stubGlobal('cancelAnimationFrame', () => {})
  // Synthetic pointer events do not establish native pointer capture in jsdom.
  vi.spyOn(Element.prototype, 'setPointerCapture').mockImplementation(() => {})
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 440, 200))
})
afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

async function plot() {
  const view = mount(Timeline, {
    props: { first, head: BigInt(at(100)), trend: sample().trend, casts: true, locale: 'en' },
  })
  frame(0)
  await nextTick()
  return view
}

it('maps pointer selections to source nanoseconds at 10 pixels per second', async () => {
  const view = await plot()
  const chart = view.get('[role="region"]')
  await chart.trigger('pointerdown', { clientX: 140, pointerId: 1 })
  await chart.trigger('pointerup', { clientX: 240, pointerId: 1 })
  expect(view.emitted('select')).toEqual([[{ startNs: at(70), endNs: at(80) }]])
})

it('zooms at the cursor and holds the viewport until latest is requested', async () => {
  const view = await plot()
  const chart = view.get('[role="region"]')
  await chart.trigger('wheel', { clientX: 240, deltaY: -100 })
  frame(1)
  await nextTick()
  const left = BigInt(chart.attributes('data-left')!)
  const right = BigInt(chart.attributes('data-right')!)
  expect((right + left) / 2n).toBe(BigInt(at(80)))
  expect(left).toBeGreaterThan(BigInt(at(60)))
  await view.setProps({ head: BigInt(at(120)) })
  frame(2)
  await nextTick()
  expect(chart.attributes('data-left')).toBe(String(left))
  await chart.trigger('keydown', { key: 'End' })
  frame(3)
  await nextTick()
  expect(chart.attributes('data-right')).toBe(at(120))
  expect(view.emitted('select')).toBeUndefined()
})

it('never commits a one-finger drag when pinching and panning', async () => {
  const view = await plot()
  const chart = view.get('[role="region"]')
  await chart.trigger('pointerdown', { clientX: 140, pointerId: 1 })
  await chart.trigger('pointerdown', { clientX: 340, pointerId: 2 })
  await chart.trigger('pointermove', { clientX: 90, pointerId: 1 })
  await chart.trigger('pointermove', { clientX: 390, pointerId: 2 })
  frame(1)
  await nextTick()
  const left = BigInt(chart.attributes('data-left')!)
  expect(left).toBeGreaterThan(BigInt(at(60)))
  await chart.trigger('pointermove', { clientX: 110, pointerId: 1 })
  await chart.trigger('pointermove', { clientX: 410, pointerId: 2 })
  frame(2)
  await nextTick()
  expect(BigInt(chart.attributes('data-left')!)).toBeLessThan(left)
  await chart.trigger('pointerup', { clientX: 110, pointerId: 1 })
  await chart.trigger('pointerup', { clientX: 410, pointerId: 2 })
  expect(view.emitted('select')).toBeUndefined()
})

it('keeps the final time visible during resize and includes ties when dragging through the end', async () => {
  let resize = () => {}
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: () => void) { resize = callback }
    observe() {}
    disconnect() {}
  })
  const view = await plot()
  const chart = view.get('[role="region"]')
  expect(chart.text()).toContain('01:40')
  vi.mocked(Element.prototype.getBoundingClientRect).mockReturnValue(new DOMRect(0, 0, 540, 180))
  resize()
  frame(1)
  await nextTick()
  expect(chart.attributes('data-left')).toBe(at(50))
  await chart.trigger('pointerdown', { clientX: 440, pointerId: 1 })
  await chart.trigger('pointerup', { clientX: 540, pointerId: 1 })
  expect(view.emitted('select')).toEqual([[{
    startNs: at(90), endNs: String(BigInt(at(100)) + 1n),
  }]])
})

it('includes all ties when selecting through the largest source timestamp', async () => {
  const view = await plot()
  const head = 9223372036854775807n
  await view.setProps({ first: head - 100000000000n, head })
  frame(1)
  await nextTick()
  const chart = view.get('[role="region"]')
  await chart.trigger('pointerdown', { clientX: 340, pointerId: 1 })
  await chart.trigger('pointerup', { clientX: 440, pointerId: 1 })
  expect(view.emitted('select')).toEqual([[{
    startNs: String(head - 10000000000n), endNs: '9223372036854775808',
  }]])
})

it('keeps a long final bin visible when the visible width is shorter than one interval', async () => {
  const view = await plot()
  const trend = Array.from({ length: 240 }, (_, i) => ({
    tsNs: at(i * 60), casts: i === 239 ? 4 : 0, events: 4, effects: 0, healthObservations: 0, localCasts: i === 239 ? 2 : 0,
  }))
  await view.setProps({ head: BigInt(at(14400)) - 1n, trend })
  frame(1)
  await nextTick()
  for (const personal of [false, true]) {
    await view.setProps({ personal })
    frame(2)
    await nextTick()
    const points = view.vm.plot.points
    expect(points.some(p => p.x >= 40 && p.x <= 440 && p.value === (personal ? 2 : 4))).toBe(true)
  }
  await view.get('[role="region"]').trigger('wheel', { clientX: 220, deltaY: -2000 })
  frame(3)
  await nextTick()
  expect(view.vm.plot.points.some(p => p.x >= 40 && p.x <= 440 && p.value === 2)).toBe(true)
})

it('uses the full two-dimensional pinch distance when fingers move vertically', async () => {
  const view = await plot()
  const chart = view.get('[role="region"]')
  await chart.trigger('pointerdown', { clientX: 240, clientY: 70, pointerId: 1 })
  await chart.trigger('pointerdown', { clientX: 240, clientY: 130, pointerId: 2 })
  await chart.trigger('pointermove', { clientX: 240, clientY: 10, pointerId: 1 })
  frame(1)
  await nextTick()
  expect(chart.attributes('data-left')).toBe(at(70))
  expect(chart.attributes('data-right')).toBe(at(90))
  await chart.trigger('pointermove', { clientX: 245, clientY: 10, pointerId: 1 })
  frame(2)
  await nextTick()
  const span = BigInt(chart.attributes('data-right')!) - BigInt(chart.attributes('data-left')!)
  expect(span).toBeGreaterThan(19_900_000_000n)
})
