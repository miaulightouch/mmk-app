import { describe, expect, it } from 'vitest'
import { keyBytes, type PushFacts, pushStateOf } from '@/lib/pushState'

const phone: PushFacts = {
  capable: true,
  ios: false,
  standalone: false,
  permission: 'default',
  here: false,
  there: false,
}

describe('pushStateOf', () => {
  it('is off until both the browser and the host hold the subscription', () => {
    expect(pushStateOf(phone)).toBe('off')
    expect(pushStateOf({ ...phone, here: true })).toBe('off')
    expect(pushStateOf({ ...phone, there: true })).toBe('off')
    expect(pushStateOf({ ...phone, permission: 'granted', here: true, there: true })).toBe('on')
  })

  it('sends an iPhone’s Safari page to the home screen, and says no to other browsers without push', () => {
    expect(pushStateOf({ ...phone, capable: false, ios: true })).toBe('install')
    // Opened from the home screen but still without push (an iOS before 16.4): nothing to do.
    expect(pushStateOf({ ...phone, capable: false, ios: true, standalone: true })).toBe('unsupported')
    expect(pushStateOf({ ...phone, capable: false })).toBe('unsupported')
  })

  it('notes a refused permission, which no tap can undo', () => {
    expect(pushStateOf({ ...phone, permission: 'denied' })).toBe('denied')
    expect(pushStateOf({ ...phone, permission: 'denied', here: true, there: true })).toBe('denied')
  })
})

describe('keyBytes', () => {
  it('reads the host’s key (base64url, no padding) as the bytes the browser subscribes against', () => {
    // 0xfb 0xff 0xfe is "-__-" in base64url ("+//+" in base64).
    expect([...keyBytes('-__-')]).toEqual([0xfb, 0xff, 0xfe])
    expect([...keyBytes('AQID')]).toEqual([1, 2, 3])
    // A length that is not a multiple of four is padded back.
    expect([...keyBytes('AQI')]).toEqual([1, 2])
    expect(
      keyBytes('BAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA'),
    ).toHaveLength(65)
  })
})
