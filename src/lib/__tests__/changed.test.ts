import { describe, expect, it } from 'vitest'
import { changed } from '@/lib/changed'

describe('changed', () => {
  it('keeps only the fields whose value differs, nested ones compared whole', () => {
    const prev = { a: 1, b: 'x', c: { d: [1, 2] }, e: null as number | null }
    expect(changed(prev, { ...prev, a: 2 })).toEqual({ a: 2 })
    expect(changed(prev, { ...prev, c: { d: [1, 2] } })).toEqual({})
    expect(changed(prev, { ...prev, c: { d: [2, 1] }, e: 0 })).toEqual({ c: { d: [2, 1] }, e: 0 })
  })

  it('sends everything when nothing was had before', () => {
    expect(changed(null, { a: 1, b: false })).toEqual({ a: 1, b: false })
  })
})
