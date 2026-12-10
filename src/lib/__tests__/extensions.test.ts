import { describe, expect, it, vi } from 'vitest'
import { chain, moved } from '@/lib/extensionOrder'
import { extText } from '@/lib/extensionText'
import { setLangPref } from '@/lib/i18n'
import { TABLES } from '@/lib/localeText'
import type { ExtensionInfo, HookInfo } from '@/lib/extensions'

const ext = (id: string, hooks: [string, HookInfo['kind']][], more: Partial<ExtensionInfo> = {}): ExtensionInfo => ({
  id,
  name: id,
  version: '1.0.0',
  description: '',
  source: id,
  ui: null,
  enabled: true,
  hooks: hooks.map(([h, kind]) => ({ key: `${id}/${h}`, kind, name: h, description: '' })),
  error: null,
  // Its texts: its name and its hooks' names are keys of these (the host checks it), in each language.
  locales: Object.fromEntries(
    Object.keys(TABLES).map((l) => [
      l,
      Object.fromEntries([id, ...hooks.map(([h]) => h)].map((k) => [k, `${k} (${l})`])),
    ]),
  ),
  ...more,
})

describe('hook order', () => {
  const list = [
    ext('a', [
      ['m1', 'middleware'],
      ['p', 'preprocessor'],
      ['m2', 'middleware'],
    ]),
    ext('b', [
      ['m', 'middleware'],
      ['l', 'listen'],
    ]),
    ext('c', [['m', 'middleware']], { enabled: false }),
  ]
  const keys = (order: string[]) => chain(list, 'middleware', order).map((c) => c.hook.key)

  it('runs in load order unless listed, as the app does', () => {
    expect(keys([])).toEqual(['a/m1', 'a/m2', 'b/m'])
    expect(keys(['b/m', 'gone/x', 'a/m2'])).toEqual(['b/m', 'a/m2', 'a/m1'])
    expect(chain(list, 'preprocessor', []).map((c) => c.ext.id)).toEqual(['a'])
  })

  it('keeps the place of hooks not shown when one is moved', () => {
    const shown = keys(['c/m', 'a/m2'])
    expect(shown).toEqual(['a/m2', 'a/m1', 'b/m'])
    expect(moved(shown, ['c/m', 'a/m2'], 2, 0)).toEqual(['b/m', 'a/m2', 'a/m1', 'c/m'])
  })
})

describe("an extension's texts", () => {
  it('are shown in the language the UI is in, with their {name}s filled', () => {
    const e = ext('a', [['m', 'middleware']], {
      locales: {
        'zh-TW': { a: '甲', sum: '{n} 擊' },
        ja: { a: 'エー', sum: '{n} ヒット' },
        en: { a: 'A', sum: '{n} hits' },
      },
    })
    setLangPref('ja')
    expect(extText(e, 'a')).toBe('エー')
    expect(extText(e, 'sum', { n: 3 })).toBe('3 ヒット')
    setLangPref('en')
    expect(extText(e, 'a')).toBe('A')
    setLangPref('zh-TW')
  })

  it('a key it has no text for shows as the key, and is reported', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    expect(extText(ext('a', []), 'nothing')).toBe('nothing')
    expect(warn).toHaveBeenCalledWith('[mmk] extension a: texts:', 'no text for nothing in zh-TW')
    warn.mockRestore()
  })

  it("one that could not be read has no texts: its name is its file's, shown as it is", () => {
    const broken = ext('x.zip', [], { name: 'x.zip', locales: {}, error: 'not a zip' })
    expect(extText(broken, broken.name)).toBe('x.zip')
  })
})
