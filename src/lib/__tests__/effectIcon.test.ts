import { describe, expect, it } from 'vitest'
import { effectIcon } from '@/lib/effectIcon'

describe('effectIcon', () => {
  const none = new Set<number>()
  const names = { buffIcons: { 1: 'buff_001', 2: 'buff_002' }, runeIcons: { 2: 'rune_001', 3: 'rune_002' } }

  it("takes a rune's own icon over the effect's", () => {
    expect(effectIcon(names, 2, none)).toEqual({ kind: 'rune', name: 'rune_001' })
    expect(effectIcon(names, 3, none)).toEqual({ kind: 'rune', name: 'rune_002' })
  })

  it("takes the effect's icon for an effect of no rune", () => {
    expect(effectIcon(names, 1, none)).toEqual({ kind: 'buff', name: 'buff_001' })
  })

  it('has none for an effect the game has no icon for, for no effect, or with names from an older core', () => {
    expect(effectIcon(names, 4, none)).toBeNull()
    expect(effectIcon(names, 0, none)).toBeNull()
    expect(effectIcon({} as never, 1, none)).toBeNull()
  })

  it('has none for an effect whose icon the game hides, also a rune one', () => {
    expect(effectIcon(names, 1, new Set([1]))).toBeNull()
    expect(effectIcon(names, 2, new Set([2]))).toBeNull()
  })
})
