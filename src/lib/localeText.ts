// The locale tables and how a text is put together from one (`{name}` values, `{n|one|other}` plurals), with nothing
// of the running UI (no Vue, no storage): lib/i18n.ts builds `t()` on it, and the e2e tests read the same texts by key
// (e2e/text.ts) so that a reworded text does not break a test.
import en from '@/locales/en'
import ja from '@/locales/ja'
import zhTW, { type Key } from '@/locales/zh-TW'

export type Lang = 'zh-TW' | 'ja' | 'en'

export const TABLES: Record<Lang, Record<Key, string>> = { 'zh-TW': zhTW, ja, en }

/** Native names: each is found by its own readers whatever the UI's language is. */
export const LANGS: { value: Lang; text: string }[] = [
  // shortcut-ok(A2): a language's own name, shown as it is in every language (not a text of one language).
  { value: 'zh-TW', text: '正體中文' },
  // shortcut-ok(A2): as above.
  { value: 'ja', text: '日本語' },
  { value: 'en', text: 'English' },
]

/** The native name of a language (LANGS). */
export const nativeName = (l: Lang): string => LANGS.find((x) => x.value === l)!.text

/** The names of the `{name}` and `{n|one|other}` in a text. */
type Names<S extends string> = S extends `${string}{${infer P}}${infer R}`
  ? (P extends `${infer N}|${string}` ? N : P) | Names<R>
  : never
type IsUnion<T, U = T> = T extends unknown ? ([U] extends [T] ? false : true) : never
/** What `t` takes after the key: the values of its `{name}`s. Where the key is not one literal (a choice of keys),
 * the values are optional, as the keys differ in what they need. */
export type Args<K extends Key> = [Names<(typeof zhTW)[K]>] extends [never]
  ? []
  : [IsUnion<K>] extends [true]
    ? [params?: Params]
    : [params: Record<Names<(typeof zhTW)[K]>, string | number>]
export type Params = Record<string, string | number>

/** `{name}` is the value of `name`; `{n|one|other}` is `one` when n is 1, else `other` (English plurals). */
export function fill(s: string, p?: Params): string {
  if (!p) return s
  return s.replace(/\{(\w+)(?:\|([^|}]*)\|([^}]*))?\}/g, (m, k: string, one?: string, many?: string) => {
    const v = p[k]
    if (v === undefined) return m
    return one === undefined ? String(v) : Number(v) === 1 ? one : many!
  })
}

/** The text of `key` in `lang`, with its values: what `t()` shows in that language (less the client's own words). */
export function text<K extends Key>(lang: Lang, key: K, ...params: Args<K>): string {
  return fill(TABLES[lang][key], params[0])
}
