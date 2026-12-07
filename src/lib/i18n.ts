// The UI's language. Texts are written in the source language (正體中文) and looked up by that text, as in gettext:
// `t('設定')` is '設定' in zh-TW and what locales/<lang>.ts holds under that key in the others. A text with no entry
// is shown as written, so a missing translation is never blank (lib/__tests__/i18n.test.ts finds them).
//
// Game text (skills, monsters, quests: stores/names.ts) comes from the selected game client's data and is not run
// through here.
import { computed, ref, watchEffect } from 'vue'
import en, { host as enHost } from '@/locales/en'
import ja, { host as jaHost } from '@/locales/ja'

export type Lang = 'zh-TW' | 'ja' | 'en'
/** `auto`: the browser's (the system's, in the app's window). */
export type LangPref = 'auto' | Lang

/** Native names: each is found by its own readers whatever the UI's language is. */
export const LANGS: { value: Lang; text: string }[] = [
  { value: 'zh-TW', text: '正體中文' },
  { value: 'ja', text: '日本語' },
  { value: 'en', text: 'English' },
]

const KEY = 'mmk.lang'
const is = (v: unknown): v is Lang => v === 'zh-TW' || v === 'ja' || v === 'en'

/** The language of the first of `tags` we have; English when none. Any Chinese is shown in 正體中文. */
export function pickLang(tags: readonly string[]): Lang {
  for (const tag of tags) {
    const l = tag.toLowerCase()
    if (l.startsWith('zh')) return 'zh-TW'
    if (l.startsWith('ja')) return 'ja'
    if (l.startsWith('en')) return 'en'
  }
  return 'en'
}
const browserLang = () =>
  pickLang(
    typeof navigator === 'undefined' ? [] : navigator.languages?.length ? navigator.languages : [navigator.language],
  )

function stored(): LangPref {
  try {
    const raw = localStorage.getItem(KEY)
    const v = raw === null ? null : JSON.parse(raw)
    return v === 'auto' || is(v) ? v : 'auto'
  } catch {
    return 'auto'
  }
}

/** What was chosen. The app keeps it in its config (src-tauri/src/config.rs) so the tray menu follows; each device
 * remembers it, to start in it before the app answers. A viewer's (remote view) is its own. */
export const langPref = ref<LangPref>(stored())
export const lang = computed<Lang>(() => (langPref.value === 'auto' ? browserLang() : langPref.value))

// The page's own language, for the browser (hyphenation, fonts, screen readers).
if (typeof document !== 'undefined')
  watchEffect(() => (document.documentElement.lang = lang.value === 'zh-TW' ? 'zh-Hant-TW' : lang.value))

export function setLangPref(p: LangPref) {
  langPref.value = p
  try {
    localStorage.setItem(KEY, JSON.stringify(p))
  } catch {
    // Storage is off (private mode): the choice lasts until the page is closed.
  }
}

const TABLES: Record<Lang, Record<string, string>> = { 'zh-TW': {}, ja, en }
export type Params = Record<string, string | number>

/** `{name}` is the value of `name`; `{n|one|other}` is `one` when n is 1, else `other` (English plurals). */
function fill(s: string, p?: Params): string {
  if (!p) return s
  return s.replace(/\{(\w+)(?:\|([^|}]*)\|([^}]*))?\}/g, (m, k: string, one?: string, many?: string) => {
    const v = p[k]
    if (v === undefined) return m
    return one === undefined ? String(v) : Number(v) === 1 ? one : many!
  })
}

/** `text` in the UI's language. Reads the language, so what calls it while rendering follows a change. */
export function t(text: string, p?: Params): string {
  return fill(TABLES[lang.value][text] ?? text, p)
}

/** Marks a text to be translated later, where it is kept (a constant) and shown with `t()` (a render). */
export const N = <T extends string>(text: T): T => text

/** Texts the app's backend writes (errors, status), which are in 正體中文; `{e}` stands for a part that varies. */
export function host(text: string): string {
  if (!text || lang.value === 'zh-TW') return text
  const h = HOST[lang.value]
  const known = h.exact[text]
  if (known) return known
  const own = TABLES[lang.value][text]
  if (own) return own
  for (const [re, to] of h.patterns) {
    const m = re.exec(text)
    if (m) return fill(to, m.groups as Params)
  }
  return text
}
const compile = (table: Record<string, string>) => ({
  exact: Object.fromEntries(Object.entries(table).filter(([k]) => !/\{\w+\}/.test(k))),
  patterns: Object.entries(table)
    .filter(([k]) => /\{\w+\}/.test(k))
    .sort(([a], [b]) => b.length - a.length)
    .map(([k, v]): [RegExp, string] => [
      new RegExp('^' + k.replace(/[.*+?^$()|[\]\\]/g, '\\$&').replace(/\{(\w+)\}/g, '(?<$1>.*)') + '$', 's'),
      v,
    ]),
})
const HOST = { ja: compile(jaHost), en: compile(enHost) }

/** For tests and tools: the table of one language. */
export const table = (l: Lang) => TABLES[l]
