// A hit's damage as a receipt: the base, then each kind of bonus (with the effects and skills behind it), then what
// the game's flags add, then what is left (the target's own factor and the roll the game puts on every hit). The numbers come
// from the backend (`HitView.calc`); this only words them.
import type { CalcGap, CalcNote, HitView, StepKind } from '@/types'
import { N, t, type Key } from '@/lib/i18n'

export type { CalcGap, CalcSource, CalcStep, HitCalc, StepKind } from '@/types'

/** The core's notes on a rule it knows only partly. */
const NOTE: Record<CalcNote, Key> = {
  factorSourceUnknown: N('analysis.noteFactorSourceUnknown'),
  coefFromExplosion: N('analysis.noteCoefFromExplosion'),
  enhanceFromBaseSkill: N('analysis.noteEnhanceFromBaseSkill'),
  seasonModuleRateUnread: N('analysis.noteSeasonModuleRateUnread'),
  basicAttackStagesShareId: N('analysis.noteBasicAttackStagesShareId'),
  killingHitCappedByHp: N('analysis.noteKillingHitCappedByHp'),
  unknown: N('analysis.noteUnknown'),
}

/** A known gap in a hit's working out, in words. */
export function gapText(g: CalcGap): string {
  switch (g.kind) {
    case 'manyCoefs':
      return t('analysis.gapManyCoefs')
    case 'gradeNotInTable':
      return t('analysis.gapGradeNotInTable', { g: g.grade })
    case 'gradeUnknown':
      return t('analysis.gapGradeUnknown')
    case 'note':
      return t(NOTE[g.note])
  }
}

export const STEP_NAME: Record<StepKind, Key> = {
  atk: N('analysis.attackBonus'),
  dmg: N('analysis.damageBonus'),
  taken: N('analysis.targetDamageTaken'),
  reduction: N('analysis.targetReduction'),
  final: N('common.finalDamage'),
  skillBonus: N('analysis.skillExtraMultiplier'),
  measured: N('analysis.measuredFactor'),
  crit: N('common.crit'),
  multiStrike: N('analysis.multiHit'),
  counter: N('analysis.counter'),
  rapid: N('analysis.rapid'),
  break: N('analysis.break'),
  execute: N('analysis.execute'),
  defence: N('analysis.targetDefenceLabel'),
  other: N('analysis.synergyBonus'),
}

/** Words for the game's marks on a hit, in the order shown; unknown ones as they come. */
const TAG_NAME: Record<string, Key> = {
  break: N('analysis.break'),
  broken: N('analysis.broken'),
  breakExtended: N('analysis.breakExtended'),
  killed: N('analysis.kill'),
  multiHit: N('analysis.multiHit'),
  doubleHit: N('analysis.doubleHit'),
  powerful: N('analysis.strongHit'),
  rapid: N('analysis.rapid'),
  counter: N('analysis.counter'),
  dot: N('analysis.dot'),
  ice: N('analysis.ice'),
  fire: N('analysis.fire'),
  lightning: N('analysis.lightning'),
  holy: N('analysis.holy'),
  dark: N('analysis.dark'),
  bleed: N('analysis.bleed'),
  poison: N('analysis.poison'),
  soul: N('analysis.soul'),
  earth: N('analysis.earth'),
  wind: N('analysis.wind'),
  water: N('analysis.water'),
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
export const STEP_NOTE: Partial<Record<StepKind, Key>> = { other: N('analysis.largestOnly'), taken: N('analysis.synergyLargestOnly') }

/** A name as compared with another: no spaces around, no trailing `+` (an enhanced skill bears its effect's name). */
const bareName = (s: string) => s.trim().replace(/\s*\++$/, '').trim()
/** The skill a source came from, as shown after its effect; none when it reads the same as the effect (as shown). */
export const triggerName = (effect: string, skill: string | null) => (skill === null || bareName(skill) === bareName(effect) ? null : skill)
/** `×1.36` for a factor, `+36%` for a bonus. */
export const times = (f: number) => t('common.times', { n: f >= 10 ? f.toFixed(1) : f.toFixed(2) })
/**
 * Whether what is left of a hit (`rest`) is within the game's own roll, so the receipt adds up: ± the tables'
 * variance, and the half point the game's whole-number damage can be off by (`actual`: the hit's damage, shield
 * included).
 */
export const withinRoll = (calc: { rest: number; variance: number }, actual: number) =>
  actual > 0 && Math.abs(calc.rest - 1) <= calc.variance + 0.5 / actual

/** The roll as words' number: "5%". */
export const rollPct = (variance: number) => `${trim(variance * 100)}%`

export const pct = (v: number) => `${v >= 0 ? '+' : '−'}${trim(Math.abs(v) * 100)}%`
const trim = (x: number) => (Math.round(x * 10) / 10).toString()

/** Skills behind each effect, as the hits' receipts name them: for the effect lists. */
export function effectSkills(hits: HitView[]) {
  const m = new Map<number, number>()
  for (const h of hits) for (const s of calcOf(h)?.steps ?? []) for (const x of s.sources) if (x.key && x.skill !== null && !m.has(x.key)) m.set(x.key, x.skill)
  return m
}
