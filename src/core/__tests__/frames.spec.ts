import { afterEach, describe, expect, it, vi } from 'vitest'
import { FrameQueue, onEachFrame, splitForwarded } from '../frames'

describe('splitForwarded', () => {
  it('reads two little-endian timestamps and the flags, and keeps the rest', () => {
    const buf = new ArrayBuffer(27)
    const view = new DataView(buf)
    view.setBigInt64(0, 1700000000123456789n, true)
    view.setBigInt64(8, -2n, true)
    view.setBigUint64(16, 1n, true)
    new Uint8Array(buf).set([9, 8, 7], 24)
    const out = splitForwarded(buf)
    expect(out.receivedUnixNs).toBe(1700000000123456789n)
    expect(out.forwardedMonoNs).toBe(-2n)
    expect(out.clockSuspect).toBe(true)
    expect([...out.event]).toEqual([9, 8, 7])
  })

  it('reports no clock step when the flag is clear', () => {
    expect(splitForwarded(new ArrayBuffer(24)).clockSuspect).toBe(false)
  })

  it('accepts a header with no event bytes', () => {
    expect(splitForwarded(new ArrayBuffer(24)).event.length).toBe(0)
  })

  it('rejects a payload shorter than the header', () => {
    expect(() => splitForwarded(new ArrayBuffer(23))).toThrow(/shorter than its header/)
  })
})

describe('FrameQueue', () => {
  it('drains in order, then is empty', () => {
    const q = new FrameQueue<number>()
    q.push(1)
    q.push(2)
    q.push(3)
    expect(q.drain()).toEqual([1, 2, 3])
    expect(q.drain()).toEqual([])
  })
})

describe('onEachFrame', () => {
  afterEach(() => vi.unstubAllGlobals())

  function fakeFrames() {
    const callbacks = new Map<number, FrameRequestCallback>()
    let next = 1
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      callbacks.set(next, cb)
      return next++
    })
    vi.stubGlobal('cancelAnimationFrame', (id: number) => callbacks.delete(id))
    return {
      frame() {
        const pending = [...callbacks.entries()]
        callbacks.clear()
        for (const [, cb] of pending) cb(0)
      },
    }
  }

  it('applies what was pushed between two frames at the next frame, once', () => {
    const frames = fakeFrames()
    const q = new FrameQueue<number>()
    const applied: number[][] = []
    onEachFrame(q, (items) => applied.push(items))
    q.push(1)
    q.push(2)
    expect(applied).toEqual([])
    frames.frame()
    expect(applied).toEqual([[1, 2]])
    frames.frame()
    expect(applied).toEqual([[1, 2]])
    q.push(3)
    frames.frame()
    expect(applied).toEqual([[1, 2], [3]])
  })

  it('keeps running after apply throws', () => {
    const frames = fakeFrames()
    const q = new FrameQueue<number>()
    const applied: number[][] = []
    onEachFrame(q, (items) => {
      applied.push(items)
      if (items[0] === 1) throw new Error('boom')
    })
    q.push(1)
    expect(() => frames.frame()).toThrow(/boom/)
    q.push(2)
    frames.frame()
    expect(applied).toEqual([[1], [2]])
  })

  it('stops after cancel', () => {
    const frames = fakeFrames()
    const q = new FrameQueue<number>()
    const apply = vi.fn<(items: number[]) => void>()
    const cancel = onEachFrame(q, apply)
    cancel()
    q.push(1)
    frames.frame()
    expect(apply).not.toHaveBeenCalled()
  })
})
