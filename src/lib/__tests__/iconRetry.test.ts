// An icon that did not load is not asked for on every tile, but is asked for again after a while, longer each time it
// fails again, and from the start once it loads (the names store, `IconOrSlot`).
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/backend', () => ({ api: {}, iconUrl: () => '', useIconsVersion: () => {} }))

const URL = '/icons/item/a.png'

async function store() {
  setActivePinia(createPinia())
  const { useNamesStore, ICON_RETRY_MS, ICON_RETRY_MAX_MS } = await import('@/stores/names')
  return { names: useNamesStore(), first: ICON_RETRY_MS, max: ICON_RETRY_MAX_MS }
}

describe('icons that did not load', () => {
  beforeEach(() => void vi.useFakeTimers())
  afterEach(() => void vi.useRealTimers())

  it('are not shown, then asked for again after the first wait', async () => {
    const { names, first } = await store()
    expect(names.iconShown(URL)).toBe(true)
    names.iconBroken(URL)
    expect(names.iconShown(URL)).toBe(false)
    vi.advanceTimersByTime(first - 1)
    expect(names.iconShown(URL)).toBe(false)
    vi.advanceTimersByTime(1)
    expect(names.iconShown(URL)).toBe(true)
  })

  it('wait twice as long each time they fail again, up to the longest wait', async () => {
    const { names, first, max } = await store()
    let wait = first
    for (let i = 0; i < 12; i++) {
      names.iconBroken(URL)
      vi.advanceTimersByTime(wait - 1)
      expect(names.iconShown(URL), `failure ${i + 1}`).toBe(false)
      vi.advanceTimersByTime(1)
      expect(names.iconShown(URL), `failure ${i + 1}`).toBe(true)
      wait = Math.min(wait * 2, max)
    }
    expect(wait).toBe(max)
  })

  it('count tiles failing together as one failure', async () => {
    const { names, first } = await store()
    names.iconBroken(URL)
    names.iconBroken(URL)
    names.iconBroken(URL)
    vi.advanceTimersByTime(first)
    expect(names.iconShown(URL)).toBe(true)
    // The next failure is the second: twice the first wait.
    names.iconBroken(URL)
    vi.advanceTimersByTime(first)
    expect(names.iconShown(URL)).toBe(false)
    vi.advanceTimersByTime(first)
    expect(names.iconShown(URL)).toBe(true)
  })

  it('start over once they load', async () => {
    const { names, first } = await store()
    names.iconBroken(URL)
    vi.advanceTimersByTime(first)
    names.iconBroken(URL)
    vi.advanceTimersByTime(first * 2)
    names.iconLoaded(URL)
    names.iconBroken(URL)
    vi.advanceTimersByTime(first)
    expect(names.iconShown(URL)).toBe(true)
  })
})
