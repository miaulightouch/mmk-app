import { describe, expect, it } from 'vitest'
import { gapText, triggerName } from '@/lib/hitCalc'
import { t } from '@/lib/i18n'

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

describe('a hit calc gap in words', () => {
  it('says our own gaps in the UI language and the core notes as given', () => {
    expect(gapText({ kind: 'manyCoefs' })).toBe(t('analysis.gapManyCoefs'))
    expect(gapText({ kind: 'gradeUnknown' })).toBe(t('analysis.gapGradeUnknown'))
    const g = gapText({ kind: 'gradeNotInTable', grade: 5 })
    expect(g).toContain('5')
    expect(g).not.toContain('{g}')
    expect(gapText({ kind: 'note', note: 'from the core' })).toBe('from the core')
  })
})
