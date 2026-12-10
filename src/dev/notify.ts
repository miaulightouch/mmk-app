// Notices the stand-in backend (src/dev/fixture.ts) answers with, in the language the device said, as the app's
// (src-tauri/src/notify.rs) put them in words. Made up: names and items are the samples'.
import type { Language, Notification, NoticeKind } from '@/types'

type Lang = 'zh-TW' | 'ja' | 'en'
type Words = Record<NoticeKind | 'soon', (who: string) => [string, string]>

const WORDS: Record<Lang, Words> = {
  'zh-TW': {
    altering: (w) => ['加工完成：精鐵錠', `${w}・金屬加工`],
    alteringAll: (w) => ['加工全部完成：金屬加工', `${w}・共 3 件，最後是精鐵錠`],
    daily: (w) => ['每日任務還沒完成', `${w}：還有 3 項，1 小時後重置`],
    weekly: (w) => ['每週任務還沒完成', `${w}：還有 2 項，6 小時後重置`],
    barter: (w) => ['以物易物：可以再買了', `${w || '帳號共用'}：高級治療藥水、精鐵礦 ×5`],
    quest: (w) => ['任務快結束：送信給村長', `${w}：30 分後到期`],
    soon: (w) => ['加工完成：皮革', `${w}・皮革加工`],
  },
  ja: {
    altering: (w) => ['加工完了：精鉄インゴット', `${w}・金属加工`],
    alteringAll: (w) => ['加工すべて完了：金属加工', `${w}・全3件、最後は精鉄インゴット`],
    daily: (w) => ['デイリーミッション未完了', `${w}：残り3件、1時間後にリセット`],
    weekly: (w) => ['ウィークリーミッション未完了', `${w}：残り2件、6時間後にリセット`],
    barter: (w) => ['物々交換：再び購入できます', `${w || 'アカウント共有'}：高級治療ポーション、精鉄鉱石 ×5`],
    quest: (w) => ['クエスト期限間近：村長へ手紙を届ける', `${w}：30分後に期限`],
    soon: (w) => ['加工完了：革', `${w}・革加工`],
  },
  en: {
    altering: (w) => ['Processing done: Fine Iron Ingot', `${w} · Metalwork`],
    alteringAll: (w) => ['All processing done: Metalwork', `${w} · 3 in all, the last Fine Iron Ingot`],
    daily: (w) => ['Daily missions unfinished', `${w}: 3 left, resets in 1 h`],
    weekly: (w) => ['Weekly missions unfinished', `${w}: 2 left, resets in 6 h`],
    barter: (w) => ['Barter: back in stock', `${w || 'Account-wide'}: Superior Healing Potion, Fine Iron Ore ×5`],
    quest: (w) => ['Quest ending soon: A Letter for the Chief', `${w}: ends in 30 min`],
    soon: (w) => ['Processing done: Leather', `${w} · Leatherwork`],
  },
}

/** The test notice (`notify_try`) in `lang`. */
export const TRY_WORDS: Record<Lang, [string, string]> = {
  'zh-TW': ['MMK 通知', '通知會像這樣顯示。'],
  ja: ['MMK の通知', '通知はこのように表示されます。'],
  en: ['MMK notification', 'Notifications look like this.'],
}

/** The language of a device that said `lang` (its setting) and `browser` (its browser's tag). */
export function deviceLang(lang: Language | undefined, browser: string): Lang {
  if (lang === 'zh-TW' || lang === 'ja' || lang === 'en') return lang
  const tag = browser.toLowerCase()
  return tag.startsWith('ja') ? 'ja' : tag.startsWith('en') ? 'en' : 'zh-TW'
}

const note = (
  id: number,
  kind: NoticeKind,
  at: number,
  lang: Lang,
  who = '冒險家',
  key: NoticeKind | 'soon' = kind,
): Notification => {
  const [title, body] = WORDS[lang][key](who)
  return { id, kind, at, character: who, title, body, quiet: false, channels: id ? ['app', 'remote'] : [], failed: [] }
}

/** A list as the app answers it at `now`: a few sent, newest first, and a few to come. */
export function sampleNotices(lang: Lang, now: number): { items: Notification[]; upcoming: Notification[] } {
  return {
    items: [
      note(4, 'altering', now - 120, lang),
      // Limited per account: for no character in particular.
      note(3, 'barter', now - 40 * 60, lang, ''),
      note(2, 'quest', now - 3 * 3600, lang, '小幫手'),
      { ...note(1, 'daily', now - 26 * 3600, lang), quiet: true },
    ],
    upcoming: [
      { ...note(0, 'altering', now + 25 * 60, lang, '冒險家', 'soon') },
      note(0, 'daily', now + 3 * 3600, lang),
      note(0, 'barter', now + 5 * 3600, lang, ''),
      note(0, 'weekly', now + 30 * 3600, lang),
    ],
  }
}
