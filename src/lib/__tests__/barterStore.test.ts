// The barter page's list lives in the app: a device that has the app's takes it, one that has only its own sends it up.
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import type { BarterTrack } from '@/types'

const setBarter = vi.fn(async (_: BarterTrack) => {})
vi.mock('@/lib/backend', () => ({ api: { setBarter: (b: BarterTrack) => setBarter(b) } }))

const mem = new Map<string, string>()
vi.stubGlobal('localStorage', {
  getItem: (k: string) => mem.get(k) ?? null,
  setItem: (k: string, v: string) => void mem.set(k, String(v)),
  removeItem: (k: string) => void mem.delete(k),
})

const HOST: BarterTrack = { tracked: [1, 2], order: [9], byArea: false, needOrder: ['item:3'] }

async function store() {
  setActivePinia(createPinia())
  const { useBarterStore } = await import('@/stores/barter')
  return useBarterStore()
}

describe('barter store', () => {
  beforeEach(() => {
    mem.clear()
    setBarter.mockClear()
  })

  it('takes the app’s list without sending it back', async () => {
    const s = await store()
    s.start(HOST)
    await nextTick()
    expect(s.tracked).toEqual([1, 2])
    expect(s.byArea).toBe(false)
    expect(setBarter).not.toHaveBeenCalled()
  })

  it('sends what this device remembered when the app has none', async () => {
    localStorage.setItem('barter.tracked', JSON.stringify([5]))
    const s = await store()
    s.start(null)
    await nextTick()
    expect(setBarter).toHaveBeenCalledWith({ tracked: [5], order: [], byArea: true, needOrder: [] })
  })

  it('sends a change made here', async () => {
    const s = await store()
    s.start(HOST)
    s.tracked = [1, 2, 7]
    await nextTick()
    expect(setBarter).toHaveBeenCalledTimes(1)
    expect(setBarter.mock.calls[0]![0].tracked).toEqual([1, 2, 7])
  })
})
