// The UI's language. Texts are looked up by key: `t('settings.capture.nic')` is that text of locales/zh-TW.ts in
// zh-TW and the one of locales/<lang>.ts in the others. The key says where a text is, not what it says, so a text can
// be reworded without touching its translations. `Key` is the keys of zh-TW.ts: a key that is not there, or a
// `{name}` that is not given, is a type error, and ja.ts and en.ts must hold exactly the same keys.
//
// Game text (skills, monsters, quests: stores/names.ts) comes from the selected game client's data and is not run
// through here.
import { computed, ref, shallowRef, watchEffect } from 'vue'
import en from '@/locales/en'
import ja from '@/locales/ja'
import zhTW, { type Key } from '@/locales/zh-TW'
import { report } from '@/lib/report'
import type { Msg } from '@/types'

export type { Key }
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
  } catch (e) {
    report('language choice: read')(e)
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
  } catch (e) {
    report('game region: read')(e)
    return null
  }
}
/** The host's service (`region_info.active`): the language of `region` follows it, with no restart of the page. */
export function setGameRegion(r: string) {
  if (r !== 'tw' && r !== 'jp') return
  gameRegion.value = r
  try {
    localStorage.setItem(REGION_KEY, r)
  } catch (e) {
    // Storage is off: known until the page is closed.
    report('game region: write')(e)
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
  } catch (e) {
    // Storage is off (private mode): the choice lasts until the page is closed.
    report('language choice: write')(e)
  }
}

const TABLES: Record<Lang, Record<Key, string>> = { 'zh-TW': zhTW, ja, en }

/** The names of the `{name}` and `{n|one|other}` in a text. */
type Names<S extends string> = S extends `${string}{${infer P}}${infer R}`
  ? (P extends `${infer N}|${string}` ? N : P) | Names<R>
  : never
type IsUnion<T, U = T> = T extends unknown ? ([U] extends [T] ? false : true) : never
/** What `t` takes after the key: the values of its `{name}`s. Where the key is not one literal (a choice of keys),
 * the values are optional, as the keys differ in what they need. */
type Args<K extends Key> = [Names<(typeof zhTW)[K]>] extends [never]
  ? []
  : [IsUnion<K>] extends [true]
    ? [params?: Params]
    : [params: Record<Names<(typeof zhTW)[K]>, string | number>]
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

/** The client's own words for labels (lib/gameTerms.ts), by the label's key. */
const gameWords = shallowRef<Partial<Record<Key, string>>>({})
export const setGameWords = (w: Partial<Record<Key, string>>) => (gameWords.value = w)

/** The text of `key` in the UI's language. Reads the language, so what calls it while rendering follows a change.
 * Where the UI is in the language of the game client the data comes from, a label the client has its own word for is
 * shown as the client says it (not our translation: that stays for the other languages, and for a client not read). */
export function t<K extends Key>(key: K, ...params: Args<K>): string {
  const own = gameRegion.value && langOfRegion(gameRegion.value) === lang.value ? gameWords.value[key] : undefined
  return fill(own ?? TABLES[lang.value][key], params[0])
}

/** Marks a key to be shown later, where it is kept (a constant) and shown with `t()` (a render). */
export const N = <K extends Key>(key: K): K => key

/** What the backend (src-tauri/src/msg.rs) sends for a text, or what a call of it fails with: a text that is not
 * ours (an error of the system, a device's name) is a string, shown as it is; a text of ours is `{ key, params }`, a
 * key of the locale files (`err.…`, `status.…`) and the values of its `{name}`s, put in the UI's language. Whatever
 * else (an `Error`) shows its message. */
export function host(m: unknown): string {
  if (typeof m === 'string') return m
  if (m instanceof Error) return m.message
  if (m && typeof m === 'object' && 'key' in m && typeof m.key === 'string') {
    if (!(m.key in zhTW)) return m.key
    const params = 'params' in m && m.params && typeof m.params === 'object' ? (m.params as Params) : undefined
    return fill(TABLES[lang.value][m.key as Key], params)
  }
  return m == null ? '' : String(m)
}

/** What a failed call threw, as a `Msg` to keep (to show with `host()`): the backend's own, or a text. */
export function asMsg(e: unknown): Msg {
  if (typeof e === 'string') return e
  if (e instanceof Error) return e.message
  if (e && typeof e === 'object' && 'key' in e && typeof e.key === 'string') return e as Msg
  return String(e)
}

/** A text of the app's own as the backend would send it, for a message the UI keeps to show with `host()`. */
export const own = (key: Key): Msg => ({ key, params: {} })

/** For tests and tools: the table of one language. */
export const table = (l: Lang): Record<Key, string> => TABLES[l]
