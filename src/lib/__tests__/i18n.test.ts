import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { beforeEach, describe, expect, it } from 'vitest'
import { host, pickLang, setLangPref, t, table } from '@/lib/i18n'

/** Every text the UI looks up: `t('…')` and `N('…')` with a literal in the source. */
function keys(): Set<string> {
  const out = new Set<string>()
  const walk = (dir: string) => {
    for (const name of readdirSync(dir)) {
      const p = join(dir, name)
      if (statSync(p).isDirectory()) {
        if (name !== '__tests__' && name !== 'locales' && name !== 'dev') walk(p)
      } else if (/\.(vue|ts)$/.test(name) && name !== 'types.ts') {
        for (const m of readFileSync(p, 'utf8').matchAll(/\b(?:t|N|text)\(\s*'((?:[^'\\]|\\.)*)'/g)) {
          const k = m[1]!.replace(/\\(.)/g, '$1')
          if (/[、一-鿿]|NPC/.test(k)) out.add(k)
        }
      }
    }
  }
  walk(fileURLToPath(new URL('../..', import.meta.url)))
  return out
}

describe('i18n', () => {
  beforeEach(() => setLangPref('zh-TW'))

  it('has every text in every language, and none that is not used', () => {
    const used = keys()
    for (const lang of ['ja', 'en'] as const) {
      expect(
        [...used].filter((k) => !table(lang)[k]),
        `missing in ${lang}`,
      ).toEqual([])
      expect(
        Object.keys(table(lang)).filter((k) => !used.has(k)),
        `unused in ${lang}`,
      ).toEqual([])
    }
  })

  it('keeps the placeholders of the source text', () => {
    const names = (s: string) => [...new Set([...s.matchAll(/\{(\w+)[|}]/g)].map((m) => m[1]))].sort()
    for (const lang of ['ja', 'en'] as const)
      for (const [k, v] of Object.entries(table(lang))) expect(names(v), `${lang}: ${k}`).toEqual(names(k))
  })

  it('picks the language of the first tag we have', () => {
    expect(pickLang(['fr-FR', 'ja-JP', 'en-US'])).toBe('ja')
    expect(pickLang(['zh-CN'])).toBe('zh-TW')
    expect(pickLang(['en-GB'])).toBe('en')
    expect(pickLang(['fr'])).toBe('en')
    expect(pickLang([])).toBe('en')
  })

  it('fills in values and English plurals', () => {
    setLangPref('en')
    expect(t('{n} 人', { n: 1 })).toBe('1 player')
    expect(t('{n} 人', { n: 3 })).toBe('3 players')
    setLangPref('ja')
    expect(t('{n} 人', { n: 3 })).toBe('3 人')
    setLangPref('zh-TW')
    expect(t('{n} 人', { n: 3 })).toBe('3 人')
  })

  it('shows a text with no translation as written', () => {
    setLangPref('en')
    expect(t('沒有這一條')).toBe('沒有這一條')
  })

  it('translates the backend’s texts, also those with a varying part', () => {
    setLangPref('en')
    expect(host('尚未選擇網路卡')).toBe('No network adapter selected')
    expect(host('Tailscale 沒有回應：boom')).toBe('Tailscale did not respond: boom')
    expect(host('簽章驗證失敗：檔案是 v1.2.0，不是 v1.3.0')).toBe(
      'Signature check failed: the file is v1.2.0, not v1.3.0',
    )
    expect(host('unknown message')).toBe('unknown message')
    setLangPref('zh-TW')
    expect(host('尚未選擇網路卡')).toBe('尚未選擇網路卡')
  })
})

describe('language following the game version', () => {
  it('is Japanese for JP, 正體中文 for TW, and the browser’s until the service is known', async () => {
    const m = await import('@/lib/i18n')
    m.setLangPref('region')
    m.setGameRegion('jp')
    expect(m.lang.value).toBe('ja')
    m.setGameRegion('tw')
    expect(m.lang.value).toBe('zh-TW')
    m.setGameRegion('xx') // not a service: ignored
    expect(m.gameRegion.value).toBe('tw')
    expect(m.langOfRegion('jp')).toBe('ja')
  })
})
