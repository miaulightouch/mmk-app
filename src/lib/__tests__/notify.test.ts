import { beforeEach, describe, expect, it } from 'vitest'
import { setLangPref } from '@/lib/i18n'
import { ago, channelNames, clockOf, minutesOf, popsUp, unreadCount, upcomingAt, withNotice } from '@/lib/notify'
import type { Notification } from '@/types'

const n = (id: number, over: Partial<Notification> = {}): Notification => ({
  id,
  kind: 'altering',
  at: 1000,
  character: '甲',
  title: 't',
  body: 'b',
  quiet: false,
  channels: ['app', 'remote'],
  failed: [],
  ...over,
})

describe('notify', () => {
  beforeEach(() => setLangPref('zh-TW'))

  it('pops up only what this device wants, and nothing of quiet hours', () => {
    const prefs = { toasts: true, muted: ['daily' as const] }
    expect(popsUp(n(1), prefs, false)).toBe(true)
    expect(popsUp(n(1, { kind: 'daily' }), prefs, true)).toBe(false)
    expect(popsUp(n(1, { quiet: true }), prefs, false)).toBe(false)
    expect(popsUp(n(1), { toasts: false, muted: [] }, true)).toBe(false)
  })

  it('pops up where the host sends it: the app’s window, or pages opened from other devices', () => {
    const prefs = { toasts: true, muted: [] }
    const appOnly = n(1, { channels: ['app', 'native'] })
    expect(popsUp(appOnly, prefs, false)).toBe(true)
    expect(popsUp(appOnly, prefs, true)).toBe(false)
    const remoteOnly = n(2, { channels: ['remote'] })
    expect(popsUp(remoteOnly, prefs, false)).toBe(false)
    expect(popsUp(remoteOnly, prefs, true)).toBe(true)
    expect(popsUp(n(3, { channels: [] }), prefs, false)).toBe(false)
  })

  it('counts those after the last seen, and takes each notice once', () => {
    const items = [n(3), n(2), n(1)]
    expect(unreadCount(items, 1)).toBe(2)
    expect(unreadCount(items, 3)).toBe(0)
    expect(withNotice(items, n(4)).map((x) => x.id)).toEqual([4, 3, 2, 1])
    expect(withNotice(items, n(2)).map((x) => x.id)).toEqual([3, 2, 1])
    expect(withNotice(items, n(4), 2).map((x) => x.id)).toEqual([4, 3])
  })

  it('says when, near now', () => {
    const now = 1_800_000_000
    expect(ago(now - 30, now)).toBe('剛剛')
    expect(ago(now - 600, now)).toBe('10 分鐘前')
    expect(ago(now - 7200, now)).toBe('2 小時前')
    expect(ago(now - 3 * 86400, now)).toMatch(/^\d+\/\d+ \d\d:\d\d$/)
    setLangPref('en')
    expect(ago(now - 600, now)).toBe('10 min ago')
    expect(upcomingAt(now + 60, now)).toMatch(/^(\d+\/\d+ )?\d\d:\d\d$/)
  })

  it('reads and writes the quiet hours as times of day', () => {
    expect(clockOf(23 * 60)).toBe('23:00')
    expect(clockOf(8 * 60 + 5)).toBe('08:05')
    expect(minutesOf('07:30', 0)).toBe(450)
    expect(minutesOf('', 99)).toBe(99)
  })
})

describe('channelNames', () => {
  beforeEach(() => setLangPref('zh-TW'))
  it('names each channel as the settings do, in a list', () => {
    expect(channelNames(['push', 'native'])).toBe('手機推播、Windows 通知')
    expect(channelNames([])).toBe('')
  })
})
