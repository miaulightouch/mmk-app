import { describe, expect, it } from 'vitest'
import { chain, moved } from '@/lib/extensionOrder'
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
