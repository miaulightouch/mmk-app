// The UI's texts as the tests find them: by locale key (src/locales/), not written out, so that rewording a text
// changes no test. The tests run the UI in 正體中文 (playwright.config.ts `locale`), so `L` is that language's text;
// `text(lang, …)` is another's.
import type { Key } from '../src/locales/zh-TW'
import { type Args, TABLES, text } from '../src/lib/localeText'

export { text }

/** The 正體中文 text of `key`, with its `{name}` values. */
export const L = <K extends Key>(key: K, ...params: Args<K>): string => text('zh-TW', key, ...params)

/** A pattern for the text of `key` where some `{name}`s are not known to the test: those given are put in as they
 * are, each other `{name}` matches `any` (default: any text). */
export function pattern<K extends Key>(key: K, given: Partial<Record<string, string | number>> = {}, any = '.+?'): RegExp {
  const parts = TABLES['zh-TW'][key].split(/(\{\w+(?:\|[^|}]*\|[^}]*)?\})/)
  return new RegExp(
    parts
      .map((p) => {
        const m = /^\{(\w+)/.exec(p)
        if (!m) return p.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
        const v = given[m[1]!]
        return v === undefined ? any : String(v).replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
      })
      .join(''),
  )
}
