import { describe, expect, it } from 'vitest'
import { gapText, rollPct, triggerName, withinRoll } from '@/lib/hitCalc'
import { t, type Key } from '@/lib/i18n'
import type { CalcNote } from '@/types'

describe('triggerName', () => {
  it('names the skill when it differs from the effect', () => {
    expect(triggerName('Ember Mark', 'Spark Lance')).toBe('Spark Lance')
    expect(triggerName('Frost Veil', 'Frost Veil Burst+')).toBe('Frost Veil Burst+')
  })
  it('leaves it out when the skill bears the effect’s own name', () => {
    expect(triggerName('Frost Veil', 'Frost Veil')).toBeNull()
    expect(triggerName(' Frost Veil', 'Frost Veil ')).toBeNull()
  })
  it('ignores trailing + on either side', () => {
    expect(triggerName('Frost Veil', 'Frost Veil+')).toBeNull()
    expect(triggerName('Frost Veil', 'Frost Veil++ ')).toBeNull()
    expect(triggerName('Frost Veil+', 'Frost Veil')).toBeNull()
  })
  it('leaves it out when there is no skill', () => {
    expect(triggerName('Frost Veil', null)).toBeNull()
  })
})

describe('withinRoll', () => {
  it('takes the roll from the tables, not a fixed ±5%', () => {
    // 0.07: a variance no table is known to have, so a fixed 5% would show.
    expect(withinRoll({ rest: 1.065, variance: 0.07 }, 100_000)).toBe(true)
    expect(withinRoll({ rest: 0.935, variance: 0.07 }, 100_000)).toBe(true)
    expect(withinRoll({ rest: 1.065, variance: 0.05 }, 100_000)).toBe(false)
    expect(withinRoll({ rest: 1.08, variance: 0.07 }, 100_000)).toBe(false)
  })
  it('allows the half point whole-number damage can be off by, and nothing for no damage', () => {
    // 10 damage: half a point is 5%.
    expect(withinRoll({ rest: 1.09, variance: 0.05 }, 10)).toBe(true)
    expect(withinRoll({ rest: 1.11, variance: 0.05 }, 10)).toBe(false)
    expect(withinRoll({ rest: 1, variance: 0.05 }, 0)).toBe(false)
  })
  it('words the roll as a percentage', () => {
    expect(rollPct(0.05)).toBe('5%')
    expect(rollPct(0.075)).toBe('7.5%')
  })
})

describe('a hit calc gap in words', () => {
  it('says our own gaps and the core notes in the UI language', () => {
    expect(gapText({ kind: 'manyCoefs' })).toBe(t('analysis.gapManyCoefs'))
    expect(gapText({ kind: 'gradeUnknown' })).toBe(t('analysis.gapGradeUnknown'))
    const g = gapText({ kind: 'gradeNotInTable', grade: 5 })
    expect(g).toContain('5')
    expect(g).not.toContain('{g}')
    expect(gapText({ kind: 'note', note: 'killingHitCappedByHp' })).toBe(t('analysis.noteKillingHitCappedByHp'))
  })

  it('words each core note as its own', () => {
    const notes: [CalcNote, Key][] = [
      ['factorSourceUnknown', 'analysis.noteFactorSourceUnknown'],
      ['coefFromExplosion', 'analysis.noteCoefFromExplosion'],
      ['enhanceFromBaseSkill', 'analysis.noteEnhanceFromBaseSkill'],
      ['seasonModuleRateUnread', 'analysis.noteSeasonModuleRateUnread'],
      ['basicAttackStagesShareId', 'analysis.noteBasicAttackStagesShareId'],
      ['killingHitCappedByHp', 'analysis.noteKillingHitCappedByHp'],
      ['unknown', 'analysis.noteUnknown'],
    ]
    const texts = notes.map(([note, key]) => {
      const text = gapText({ kind: 'note', note })
      expect(text, note).toBe(t(key))
      expect(text, note).not.toBe(key)
      return text
    })
    expect(new Set(texts).size).toBe(notes.length)
  })
})
