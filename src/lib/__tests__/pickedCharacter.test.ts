import { describe, expect, it } from 'vitest'
import { pickedOf } from '@/lib/pickedCharacter'

describe('pickedOf', () => {
  const chars = [
    { id: '2', name: 'Same' },
    { id: '1', name: 'Same' },
  ]
  it('finds the picked character by its key, not its name', () => {
    expect(pickedOf(chars, '1')).toBe(chars[1])
    expect(pickedOf(chars, '2')).toBe(chars[0])
  })
  it('falls back to the one told of last when none is picked or the picked one is gone', () => {
    expect(pickedOf(chars, null)).toBe(chars[0])
    expect(pickedOf(chars, '9')).toBe(chars[0])
    expect(pickedOf([], '1')).toBeUndefined()
  })
})
