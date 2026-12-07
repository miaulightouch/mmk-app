import { describe, expect, it } from 'vitest'
import { PAD, fit } from '@/lib/columns'

describe('fit', () => {
  it('takes digits and signs as one ch each', () => {
    expect(fit(['1,234']).width).toBe(`calc(max((5ch)) + ${PAD})`)
  })
  it('takes CJK characters as one em each, beside the ch of the rest', () => {
    expect(fit(['12.3萬']).width).toBe(`calc(max((4ch + 1em)) + ${PAD})`)
  })
  it('has one term per length, the widest of them winning in CSS', () => {
    expect(fit(['1', '22', '33', 'DPS', '占比']).width).toBe(`calc(max((1ch), (2ch), (3ch), (0ch + 2em)) + ${PAD})`)
  })
})
