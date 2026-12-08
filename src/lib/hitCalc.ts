// A hit's damage as a receipt: the base, then each kind of bonus (with the effects and skills behind it), then what
// the game's flags add, then what is left (the target's own factor and the ±5% the game rolls). The numbers come
// from the backend (`HitView.calc`); this only words them.
import type { HitView, StepKind } from '@/types'
import { N, t } from '@/lib/i18n'

export type { CalcSource, CalcStep, HitCalc, StepKind } from '@/types'

export const STEP_NAME: Record<StepKind, string> = {
  atk: N('攻擊力加成'),
  dmg: N('傷害加成'),
  taken: N('目標受到傷害'),
  reduction: N('目標減傷'),
  final: N('最終傷害'),
  skillBonus: N('技能額外倍率'),
  measured: N('實測係數'),
  crit: N('爆擊'),
  multiHit: N('多段'),
  counter: N('反擊'),
  rapid: N('連擊'),
  break: N('破防'),
  execute: N('處決'),
  defence: N('目標防禦'),
  other: N('協同加成'),
}

/** Words for the game's marks on a hit, in the order shown; unknown ones as they come. */
const TAG_NAME: Record<string, string> = {
  break: N('破防'),
  broken: N('破防中'),
  breakExtended: N('延長破防'),
  killed: N('擊殺'),
  multiHit: N('多段'),
  doubleHit: N('雙擊'),
  powerful: N('強擊'),
  rapid: N('連擊'),
  counter: N('反擊'),
  dot: N('持續傷害'),
  ice: N('冰'),
  fire: N('火'),
  lightning: N('雷'),
  holy: N('聖'),
  dark: N('暗'),
  bleed: N('流血'),
  poison: N('毒'),
  soul: N('靈魂'),
  earth: N('地'),
  wind: N('風'),
  water: N('水'),
}
export const tagName = (tag: string) => (TAG_NAME[tag] ? t(TAG_NAME[tag]) : tag)
export const tagsOf = (h: HitView) => (h.tags ?? []).filter((t) => t !== 'crit').sort((a, b) => order(a) - order(b))
const order = (t: string) => {
  const i = Object.keys(TAG_NAME).indexOf(t)
  return i < 0 ? 99 : i
}
export const calcOf = (h: HitView) => h.calc ?? null

/** What a step's kind does with its sources: add them up, or (final damage) multiply. */
export const multiplies = (k: StepKind) => k === 'final'
/** Steps where only the biggest source counts (assumed). */
export const STEP_NOTE: Partial<Record<StepKind, string>> = { other: N('只算最大的一個（推論）'), taken: N('協同類只算最大的一個（推論）') }

/** A name as compared with another: no spaces around, no trailing `+` (an enhanced skill bears its effect's name). */
const bareName = (s: string) => s.trim().replace(/\s*\++$/, '').trim()
/** The skill a source came from, as shown after its effect; none when it reads the same as the effect (as shown). */
export const triggerName = (effect: string, skill: string | null) => (skill === null || bareName(skill) === bareName(effect) ? null : skill)
/** `×1.36` for a factor, `+36%` for a bonus. */
export const times = (f: number) => `×${f >= 10 ? f.toFixed(1) : f.toFixed(2)}`
export const pct = (v: number) => `${v >= 0 ? '+' : '−'}${trim(Math.abs(v) * 100)}%`
const trim = (x: number) => (Math.round(x * 10) / 10).toString()

/** Skills behind each effect, as the hits' receipts name them: for the effect lists. */
export function effectSkills(hits: HitView[]) {
  const m = new Map<number, number>()
  for (const h of hits) for (const s of calcOf(h)?.steps ?? []) for (const x of s.sources) if (x.key && x.skill !== null && !m.has(x.key)) m.set(x.key, x.skill)
  return m
}
