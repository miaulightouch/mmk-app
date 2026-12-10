import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { beforeEach, describe, expect, it } from 'vitest'
import { asMsg, host, own, pickLang, setLangPref, t, table } from '@/lib/i18n'

const SRC = fileURLToPath(new URL('../..', import.meta.url))
const TAURI = fileURLToPath(new URL('../../../src-tauri/src', import.meta.url))

/** The files under `dir` with an extension in `exts`, tests and the locales left out. */
function sources(dir: string, exts: RegExp): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) return name === '__tests__' || name === 'locales' ? [] : sources(p, exts)
    return exts.test(name) ? [p] : []
  })
}

/** Every string literal of the sources shaped like a key (`page.thing`): what the UI and the backend refer to.
 * Limits (known): a key put together at run time is not found (the types stop that in the UI: `t()` takes a `Key`,
 * and a table holds `Key`s; the Rust side has none, see `texts.rs`); a key written in a comment at the end of a line,
 * or inside a string that is not a use, counts as used. */
function mentioned(): Set<string> {
  const out = new Set<string>()
  for (const p of [...sources(SRC, /\.(vue|ts)$/), ...sources(TAURI, /\.rs$/)])
    for (const m of readFileSync(p, 'utf8')
      .replace(/^\s*(?:\/\/|\/\*|\*).*$/gm, '') // a key named in a comment is not a use
      .matchAll(/["']([a-z][A-Za-z]*(?:\.[A-Za-z0-9]+)+)["']/g))
      out.add(m[1]!)
  return out
}

describe('i18n', () => {
  beforeEach(() => setLangPref('zh-TW'))

  it('has the same keys in every language, and none that nothing refers to', () => {
    const keys = Object.keys(table('zh-TW')).sort()
    for (const lang of ['ja', 'en'] as const) expect(Object.keys(table(lang)).sort(), lang).toEqual(keys)
    const used = mentioned()
    expect(
      keys.filter((k) => !used.has(k)),
      'not referred to',
    ).toEqual([])
  })

  it('has every key the backend sends or writes itself', () => {
    const zh = table('zh-TW') as Record<string, string>
    const sent = new Set<string>()
    for (const p of sources(TAURI, /\.rs$/))
      for (const m of readFileSync(p, 'utf8').matchAll(/"((?:err|status|notice|tray)(?:\.[A-Za-z0-9]+)+)[" ]/g))
        sent.add(m[1]!)
    expect([...sent].filter((k) => !(k in zh))).toEqual([])
  })

  it('keeps the placeholders of the zh-TW text', () => {
    const names = (s: string) => [...new Set([...s.matchAll(/\{(\w+)[|}]/g)].map((m) => m[1]))].sort()
    for (const lang of ['ja', 'en'] as const)
      for (const [k, v] of Object.entries(table(lang)))
        expect(names(v), `${lang}: ${k}`).toEqual(names(table('zh-TW')[k as never]))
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
    expect(t('common.peopleN', { n: 1 })).toBe('1 player')
    expect(t('common.peopleN', { n: 3 })).toBe('3 players')
    setLangPref('ja')
    expect(t('common.peopleN', { n: 3 })).toBe('3 人')
    setLangPref('zh-TW')
    expect(t('common.peopleN', { n: 3 })).toBe('3 人')
  })

  it('translates the backend’s texts, also those with a varying part', () => {
    const key = (k: string, params: Record<string, string> = {}) => ({ key: k, params })
    setLangPref('en')
    expect(host(key('err.capture.noNic'))).toBe('No network adapter selected')
    expect(host(key('err.tailscale.noResponse', { e: 'boom' }))).toBe('Tailscale did not respond: boom')
    expect(host(key('err.update.signatureVersion', { a: '1.2.0', b: '1.3.0' }))).toBe(
      'Signature check failed: the file is v1.2.0, not v1.3.0',
    )
    // A text that is not ours is shown as it is, even one that looks like a key; one of ours with no text is its key.
    expect(host('unknown message')).toBe('unknown message')
    expect(host('err.capture.noNic')).toBe('err.capture.noNic')
    expect(host(key('err.no.such.key'))).toBe('err.no.such.key')
    expect(host(new Error('os error 5'))).toBe('os error 5')
    expect(host(null)).toBe('')
    setLangPref('zh-TW')
    expect(host(key('err.capture.noNic'))).toBe('尚未選擇網路卡')
  })

  it('keeps what a failed call threw as a Msg', () => {
    expect(asMsg('x')).toBe('x')
    expect(asMsg(new Error('y'))).toBe('y')
    expect(asMsg({ key: 'err.capture.noNic', params: {} })).toEqual({ key: 'err.capture.noNic', params: {} })
    expect(asMsg(5)).toBe('5')
    expect(host(own('common.loading'))).toBe(t('common.loading'))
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
