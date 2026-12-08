import { describe, expect, it } from 'vitest'
import { triggerName } from '@/lib/hitCalc'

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
