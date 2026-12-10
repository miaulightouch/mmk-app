// The texts the Rust side writes itself (the tray menu, the notices: `tray.…` and `notice.…` in src/locales, and the
// few in SHARED that the pages use too) go to src-tauri/src/locales.json, which the backend reads
// (src-tauri/src/texts.rs). `npm run locales` writes it; CI checks it is current.
import { writeFileSync } from 'node:fs'
import en from '../src/locales/en.ts'
import ja from '../src/locales/ja.ts'
import zhTW from '../src/locales/zh-TW.ts'

/** Texts the notices say as the pages do: one text for both. */
const SHARED = new Set(['common.countOf', 'common.nameUnknown'])
const mine = (table) =>
  Object.fromEntries(
    Object.entries(table)
      .filter(([k]) => /^(tray|notice)\./.test(k) || SHARED.has(k))
      .sort(([a], [b]) => (a < b ? -1 : 1)),
  )
const out = { 'zh-TW': mine(zhTW), ja: mine(ja), en: mine(en) }
writeFileSync(new URL('../src-tauri/src/locales.json', import.meta.url), JSON.stringify(out, null, 2) + '\n')
