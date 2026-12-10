// A text of the game as the app worked it out (`Piece[]`, src-tauri/src/rules.rs `game_text`), to show: a marker the
// app could not fill in shows as the locale's word for one.
import { t } from '@/lib/i18n'
import type { Piece } from '@/types'

export function shownText(text: readonly Piece[]): string {
  return text.map((p) => ('text' in p ? p.text : t('notice.unknownWord'))).join('')
}
