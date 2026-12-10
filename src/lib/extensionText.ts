// An extension's texts (manifest.json `locales`), apart from lib/extensions.ts so that what shows them needs nothing of
// the backend.
import { lang } from '@/lib/i18n'
import { fill, type Params } from '@/lib/localeText'
import { report } from '@/lib/report'
import type { ExtensionInfo } from '@/types'

/**
 * An extension's text of `key` in the language MMK is shown in. What it shows is always a key of its texts, in every
 * language MMK has (src-tauri's host does not use one that is short of any). One that could not be read has none:
 * its `name` is its file's name, and only that is shown of it.
 */
export function extText(e: ExtensionInfo, key: string, params?: Params): string {
  if (!Object.keys(e.locales).length) return key
  const text = e.locales[lang.value]?.[key]
  if (text === undefined) {
    // The host checked every text it shows; a key with no text here is a key the page asked for that it has not.
    report(`extension ${e.id}: texts`)(`no text for ${key} in ${lang.value}`)
    return key
  }
  return fill(text, params)
}
