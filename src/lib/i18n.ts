// The UI's language. Texts are written in the source language (正體中文) and looked up by that text, as in gettext:
// `t('設定')` is '設定' in zh-TW and what locales/<lang>.ts holds under that key in the others. A text with no entry
// is shown as written, so a missing translation is never blank (lib/__tests__/i18n.test.ts finds them).
//
// Game text (skills, monsters, quests: stores/names.ts) comes from the selected game client's data and is not run
// through here.
import { computed, ref, shallowRef, watchEffect } from 'vue'
import en, { host as enHost } from '@/locales/en'
import ja, { host as jaHost } from '@/locales/ja'

export type Lang = 'zh-TW' | 'ja' | 'en'
/** `auto`: the browser's (the system's, in the app's window). `region`: the game's service MMK follows (台版 in
 * 正體中文, 日版 in 日本語). */
export type LangPref = 'auto' | 'region' | Lang

/** Native names: each is found by its own readers whatever the UI's language is. */
export const LANGS: { value: Lang; text: string }[] = [
  { value: 'zh-TW', text: '正體中文' },
  { value: 'ja', text: '日本語' },
  { value: 'en', text: 'English' },
]

const KEY = 'mmk.lang'
const REGION_KEY = 'mmk.region'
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
    return v === 'auto' || v === 'region' || is(v) ? v : 'auto'
  } catch {
    return 'auto'
  }
}

/** The service MMK follows ("tw", "jp"), as the host last said; null until known. Remembered like the choice, to
 * start in the right language before the host answers. */
export const gameRegion = ref<string | null>(storedRegion())
function storedRegion(): string | null {
  try {
    const v = localStorage.getItem(REGION_KEY)
    return v === 'tw' || v === 'jp' ? v : null
  } catch {
    return null
  }
}
/** The host's service (`region_info.active`): the language of `region` follows it, with no restart of the page. */
export function setGameRegion(r: string) {
  if (r !== 'tw' && r !== 'jp') return
  gameRegion.value = r
  try {
    localStorage.setItem(REGION_KEY, r)
  } catch {
    // Storage is off: known until the page is closed.
  }
}
/** The language of a service's client: 日版 is Japanese; 台版 (and anything else) 正體中文. */
export const langOfRegion = (r: string): Lang => (r === 'jp' ? 'ja' : 'zh-TW')

/** What was chosen. The app keeps it in its config (src-tauri/src/config.rs) so the tray menu follows; each device
 * remembers it, to start in it before the app answers. A viewer's (remote view) is its own. */
export const langPref = ref<LangPref>(stored())
export const lang = computed<Lang>(() =>
  langPref.value === 'auto'
    ? browserLang()
    : langPref.value === 'region'
      ? gameRegion.value
        ? langOfRegion(gameRegion.value)
        : browserLang() // the service is not known yet
      : langPref.value,
)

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

/** The client's own words for labels (lib/gameTerms.ts), by the label's source text. */
const gameWords = shallowRef<Record<string, string>>({})
export const setGameWords = (w: Record<string, string>) => (gameWords.value = w)

/** `text` in the UI's language. Reads the language, so what calls it while rendering follows a change. Where the UI
 * is in the language of the game client the data comes from, a label the client has its own word for is shown as
 * the client says it (not our translation: that stays for the other languages, and for a client not read). */
export function t(text: string, p?: Params): string {
  const own = gameRegion.value && langOfRegion(gameRegion.value) === lang.value ? gameWords.value[text] : undefined
  return fill(own ?? TABLES[lang.value][text] ?? text, p)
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
