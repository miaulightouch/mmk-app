// The labels the game client has its own word for (GameData.ui_terms, by the id the core gives each), shown in the
// client's language in place of our translation. `TERMS` maps an id to the key of the label (the one `t()` is called
// with); the ids are the core's `UI_TERMS`.
import { setGameWords, type Key } from './i18n'

export const TERMS = {
  btn_close: 'common.close',
  btn_confirm: 'common.ok',
  btn_use: 'common.use',
  btn_show: 'common.display',
  btn_hide: 'common.hide',
  btn_cancel: 'common.cancel',
  sort: 'barter.reorder',
  epic: 'quests.epic',
  stat_crit: 'common.crit',
  stat_break: 'analysis.break',
  cat_weapon: 'character.weapon',
  cat_top: 'character.top',
  cat_gloves: 'character.gloves',
  cat_shoes: 'character.shoes',
  cat_necklace: 'character.necklace',
  cat_emblem: 'character.emblem',
  cat_bag: 'common.bag',
  cat_rune: 'character.rune',
  cat_raid: 'progress.raids',
  cat_arbeit: 'quests.partTimeJobs',
  inv_money: 'character.currencies',
  inv_quest: 'quests.quests',
  shop_member: 'progress.member',
  rank_power: 'character.combatScore',
  rank_abyss: 'progress.abyss',
  blackhole: 'progress.blackHoles',
  buff_strong: 'analysis.strongHit',
  buff_counter: 'analysis.counter',
} as const satisfies Record<string, Key>

/** Hands the client's words (by id) to `t()`. Ids the app does not know are left out. */
export function setGameTerms(terms: Record<string, string> | undefined) {
  const words: Partial<Record<Key, string>> = {}
  for (const [id, text] of Object.entries(terms ?? {})) {
    const key = (TERMS as Record<string, Key>)[id]
    if (key && text) words[key] = text
  }
  setGameWords(words)
}
