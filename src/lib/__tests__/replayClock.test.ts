// A saved fight played again by one viewer: its own clock, speed, pause, jumps and end.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useReplayClock } from '@/lib/replayClock'
import type { MeterView, ReplayFrame } from '@/types'

const END = 10
const view = (id: number, at: number) => ({ id, duration: at }) as unknown as MeterView

/** The times asked for, in order, and the views shown. */
let asked: [number, number][] = []
let shown: (MeterView | null)[] = []
const last = () => shown[shown.length - 1] ?? null

/** How long the backend takes to answer. */
let delay = 0

async function fetch(id: number, at: number): Promise<ReplayFrame> {
  asked.push([id, at])
  if (delay) await new Promise((r) => setTimeout(r, delay))
  if (id === 404) throw { key: 'err.fight.notFound', params: {} }
  const t = Math.min(at, END)
  return { view: view(id, t), at: t, end: END }
}

const clock = () => useReplayClock(fetch, (v) => shown.push(v))
/** Let `ms` pass, and the frames asked for meanwhile arrive. */
const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms)

beforeEach(() => {
  vi.useFakeTimers()
  asked = []
  shown = []
  delay = 0
})
afterEach(() => vi.useRealTimers())

describe('replay clock', () => {
  it('plays from the start at its speed and stops at the end', async () => {
    const c = clock()
    c.play(2, 4)
    await pass(0)
    expect(shown[0]).toBeNull()
    expect(last()?.id).toBe(2)
    expect(c.replay.value?.end).toBe(END)
    await pass(1000)
    expect(c.replay.value!.at).toBeCloseTo(4, 0)
    expect(last()!.duration).toBeCloseTo(4, 0)
    await pass(2000)
    expect(c.replay.value!.at).toBe(END)
    expect(c.replay.value!.playing).toBe(false)
    const n = asked.length
    await pass(2000)
    expect(asked.length).toBe(n)
  })

  it('pauses, goes on, changes speed and jumps', async () => {
    const c = clock()
    c.play(3)
    await pass(1000)
    c.togglePlay()
    const at = c.replay.value!.at
    await pass(2000)
    expect(c.replay.value!.at).toBe(at)
    c.setSpeed(2)
    c.togglePlay()
    await pass(1000)
    expect(c.replay.value!.at).toBeCloseTo(at + 2, 0)
    c.seek(1)
    await pass(0)
    expect(last()!.duration).toBeCloseTo(1, 0)
    c.seek(99)
    expect(c.replay.value!.at).toBe(END)
  })

  it('plays again from the start once it reached its end', async () => {
    const c = clock()
    c.play(3, 16)
    await pass(1000)
    expect(c.replay.value!.playing).toBe(false)
    c.togglePlay()
    expect(c.replay.value!.at).toBe(0)
    expect(c.replay.value!.playing).toBe(true)
  })

  it('opens a fight at its end, paused, and plays it from the start', async () => {
    const c = clock()
    c.open(5, 2)
    await pass(0)
    expect(shown).not.toContain(null)
    expect(last()).toMatchObject({ id: 5, duration: END })
    expect(c.replay.value).toMatchObject({ at: END, end: END, playing: false, speed: 2 })
    const n = asked.length
    await pass(2000)
    expect(asked.length).toBe(n)
    c.togglePlay()
    expect(c.replay.value).toMatchObject({ at: 0, playing: true })
    await pass(1000)
    expect(c.replay.value!.at).toBeCloseTo(2, 0)
    c.seek(7)
    await pass(0)
    expect(last()!.duration).toBeCloseTo(7, 0)
  })

  it('plays from the start when asked to before the end is known', async () => {
    delay = 100
    const c = clock()
    c.open(5)
    c.togglePlay()
    expect(c.replay.value).toMatchObject({ at: 0, playing: true })
    await pass(600)
    expect(c.replay.value!.at).toBeGreaterThan(0)
    expect(c.replay.value!.at).toBeLessThan(1)
  })

  it('asks for nothing more once ended, and drops what was on its way', async () => {
    const c = clock()
    c.play(3)
    await pass(500)
    c.end()
    expect(c.replay.value).toBeNull()
    const [a, s] = [asked.length, shown.length]
    await pass(2000)
    expect([asked.length, shown.length]).toEqual([a, s])
  })

  it('asks for the latest time only while dragging', async () => {
    const c = clock()
    c.play(3)
    await pass(0)
    c.togglePlay()
    delay = 100
    asked = []
    for (const at of [1, 2, 3, 4, 5]) c.seek(at)
    await pass(500)
    expect(asked).toEqual([
      [3, 1],
      [3, 5],
    ])
    expect(last()!.duration).toBe(5)
  })

  it('says why a fight cannot be played', async () => {
    const c = clock()
    c.play(404)
    await pass(0)
    expect(c.replay.value?.error).toEqual({ key: 'err.fight.notFound', params: {} })
    expect(c.replay.value?.playing).toBe(false)
  })
})
