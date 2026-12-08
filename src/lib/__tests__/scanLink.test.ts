import { afterEach, describe, expect, it, vi } from 'vitest'
import { adopt, parseLink } from '@/lib/scanLink'

describe('scanLink', () => {
  it('takes the key of a link', () => {
    expect(parseLink(' https://host.example:16800/?k=abc ')?.key).toBe('abc')
    expect(parseLink('http://192.0.2.1:16800/?k=a%2Bb')?.key).toBe('a+b')
  })
  it('refuses what is not a link with a key', () => {
    for (const s of ['', 'hello', 'https://host.example/', 'javascript:alert(1)?k=1', 'ftp://host.example/?k=1']) {
      expect(parseLink(s)).toBeNull()
    }
  })
  describe('adopt', () => {
    afterEach(() => vi.unstubAllGlobals())
    it('keeps the key and reloads on the same host; opens another address of it', () => {
      const store = new Map<string, string>()
      vi.stubGlobal('localStorage', { setItem: (k: string, v: string) => store.set(k, v) })
      const reload = vi.fn()
      const here = { origin: 'https://host.example:16800', reload, href: '' } as unknown as Location
      adopt(parseLink('https://host.example:16800/?k=new')!, here)
      expect(store.get('mmk.webKey')).toBe('new')
      expect(reload).toHaveBeenCalled()
      adopt(parseLink('http://192.0.2.1:16800/?k=other')!, here)
      expect(here.href).toBe('http://192.0.2.1:16800/?k=other')
      expect(store.get('mmk.webKey')).toBe('new')
    })
  })
})
