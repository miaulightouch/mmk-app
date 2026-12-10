// The part-time job board's words. The board itself (its jobs, where each is, when it is renewed) the app works out
// by the game's rules (src-tauri/src/rules.rs, `ArbeitBoard`); past its renewal it is of the time before.
import { N, type Key } from '@/lib/i18n'
import type { ArbeitDifficulty, ArbeitStatus } from '@/types'

export const DIFFICULTY: Record<Exclude<ArbeitDifficulty, 'unknown'>, Key> = {
  easy: N('quests.easy'),
  normal: N('quests.normal'),
  hard: N('quests.hard'),
}
export const STATUS: Record<ArbeitStatus, Key> = {
  open: N('quests.open'),
  accepted: N('quests.progress'),
  done: N('common.done'),
}
