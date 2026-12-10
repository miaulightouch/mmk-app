import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { readStored, usePersisted } from '@/lib/persisted'

const store = new Map<string, string>()
vi.stubGlobal('localStorage', {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, String(v)),
  removeItem: (k: string) => void store.delete(k),
})
beforeEach(() => store.clear())

describe('readStored', () => {
  it('gives the fallback when nothing is stored', () => {
    expect(readStored('x', 3)).toBe(3)
  })

  it('reads booleans, and falls back on anything else', () => {
    store.set('b', 'true')
    expect(readStored('b', false)).toBe(true)
    store.set('b', '"yes"')
    expect(readStored('b', false)).toBe(false)
  })

  it('reads numbers, and falls back on anything else', () => {
    store.set('n', '3')
    expect(readStored('n', 1)).toBe(3)
    store.set('n', 'abc')
    expect(readStored('n', 1)).toBe(1)
    store.set('n', '""')
    expect(readStored('n', 1)).toBe(1)
  })

  it('reads strings, and falls back on what is not JSON', () => {
    store.set('s', '"en"')
    expect(readStored('s', 'cjk')).toBe('en')
    store.set('s', 'en')
    expect(readStored('s', 'cjk')).toBe('cjk')
  })

  it('reads arrays, and falls back on anything else', () => {
    store.set('a', '["a"]')
    expect(readStored<string[]>('a', [])).toEqual(['a'])
    store.set('a', '{"a":1}')
    expect(readStored<string[]>('a', [])).toEqual([])
  })
})

describe('usePersisted', () => {
  it('starts from what is stored and stores changes', async () => {
    store.set('p', '2')
    const r = usePersisted('p', 1)
    expect(r.value).toBe(2)
    r.value = 5
    await nextTick()
    expect(store.get('p')).toBe('5')
  })
})
