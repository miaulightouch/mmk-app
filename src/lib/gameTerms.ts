// The labels the game client has its own word for (GameData.ui_terms, by the id the core gives each), shown in the
// client's language in place of our translation. `TERMS` maps an id to the label's source text (the key `t()` is
// called with); the core's list of ids is `UI_TERMS` in mmk-core.
import { setGameWords } from './i18n'

export const TERMS = {
  btn_close: '關閉',
  btn_confirm: '確認',
  btn_use: '使用',
  btn_show: '顯示',
  btn_hide: '隱藏',
  btn_cancel: '取消',
  sort: '排序',
  epic: '史詩',
  stat_crit: '暴擊',
  stat_break: '破防',
  cat_weapon: '武器',
  cat_top: '上衣',
  cat_gloves: '手套',
  cat_shoes: '鞋子',
  cat_necklace: '項鍊',
  cat_emblem: '徽章',
  cat_bag: '背包',
  cat_rune: '符文',
  cat_raid: '團隊副本',
  cat_arbeit: '兼職',
  cat_dungeon: '副本',
  inv_items: '道具',
  inv_pet: '寵物',
  inv_money: '貨幣',
  inv_quest: '任務',
  shop_member: '會員',
  rank_power: '戰鬥力',
  rank_abyss: '深淵',
  blackhole: '黑色坑洞',
  hub_all: '全部',
  hub_other: '其他',
  buff_strong: '強擊',
  buff_counter: '反擊',
  buff_inbattle: '戰鬥中',
} as const

/** Hands the client's words (by id) to `t()`. Ids the app does not know are left out. */
export function setGameTerms(terms: Record<string, string> | undefined) {
  const words: Record<string, string> = {}
  for (const [id, text] of Object.entries(terms ?? {})) {
    const source = (TERMS as Record<string, string>)[id]
    if (source && text) words[source] = text
  }
  setGameWords(words)
}
