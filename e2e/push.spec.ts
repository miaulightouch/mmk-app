// Web Push on a phone: the viewer's settings page turns it on (the browser's push service and the worker are faked
// here: the browser's own would need a real push service), and the host hears of it (src/dev/fixture.ts keeps what it
// is told). What the host sends, and how, is src-tauri/src/push.rs's own tests (the RFC's vectors, a fake service).
import type { Page } from '@playwright/test'
import { expect, open, test } from './lib'
import { L } from './text'

/** What a phone's browser has for push, made up: no permission asked of anyone, and a subscription to nowhere. */
async function fakeBrowser(
  page: Page,
  how: { permission?: NotificationPermission; ios?: boolean; push?: boolean } = {},
) {
  await page.addInitScript((how) => {
    const w = window as unknown as Record<string, unknown>
    if (how.ios) {
      Object.defineProperty(navigator, 'userAgent', {
        get: () => 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148',
      })
    }
    if (how.push === false) {
      delete w.PushManager
      return
    }
    let sub: unknown = null
    const key = new Uint8Array(65)
    const subscription = {
      endpoint: 'https://web.push.apple.com/made-up',
      options: { applicationServerKey: key.buffer },
      toJSON: () => ({
        endpoint: 'https://web.push.apple.com/made-up',
        keys: { p256dh: 'B' + 'A'.repeat(86), auth: 'A'.repeat(22) },
      }),
      unsubscribe: async () => ((sub = null), true),
    }
    const registration = {
      pushManager: {
        getSubscription: async () => sub,
        subscribe: async (o: { userVisibleOnly: boolean }) => {
          if (!o.userVisibleOnly) throw new Error('a phone must show every message it takes')
          return (sub = subscription)
        },
      },
    }
    // Playwright’s WebKit has no Notification at all.
    if (typeof Notification === 'undefined') w.Notification = function Notification() {}
    let permission = how.permission ?? 'default'
    Object.defineProperty(Notification, 'permission', { get: () => permission })
    Notification.requestPermission = async () => (permission = how.permission === 'denied' ? 'denied' : 'granted')
    Object.defineProperty(navigator, 'serviceWorker', {
      value: {
        register: async () => registration,
        getRegistration: async () => registration,
        ready: Promise.resolve(registration),
      },
    })
    ;(w as { PushManager?: unknown }).PushManager = function PushManager() {}
  }, how)
}

const phoneSettings = async (page: Page) => {
  await page.evaluate(() => (location.hash = '#/settings?tab=notify'))
  await expect(page.getByRole('heading', { name: L('common.notifications') })).toBeVisible()
}

test('a phone turns push on, tries it and turns it off', async ({ page }) => {
  await fakeBrowser(page)
  await open(page, { viewer: true })
  await phoneSettings(page)
  await expect(page.getByText(L('viewerSettings.pushWorksClosed'))).toBeVisible()
  await page.getByRole('button', { name: L('viewerSettings.enablePush') }).click()
  await expect(page.getByText(L('viewerSettings.pushEnabled'))).toBeVisible()
  // The host keeps it by this device’s id (the stand-in answers for it, so a reload would forget): a try is asked for this device.
  await page.getByRole('button', { name: L('viewerSettings.testPush') }).click()
  await expect(page.getByRole('status').filter({ hasText: L('settings.notify.sent') })).toBeVisible()
  const id = await page.evaluate(() => localStorage.getItem('mmk.deviceId'))
  expect(
    await page.evaluate(() => (window as unknown as { __fixturePushTests?: string[] }).__fixturePushTests),
  ).toEqual([id])
  await page.getByRole('button', { name: L('viewerSettings.disablePush') }).click()
  await expect(page.getByRole('button', { name: L('viewerSettings.enablePush') })).toBeVisible()
})

test('a refused permission is told, with where to allow it', async ({ page }) => {
  await fakeBrowser(page, { permission: 'denied' })
  await open(page, { viewer: true })
  await phoneSettings(page)
  await expect(page.getByText(L('viewerSettings.permissionDenied'))).toBeVisible()
  await expect(page.getByRole('button', { name: L('viewerSettings.enablePush') })).toHaveCount(0)
})

test('an iPhone’s Safari page is sent to the home screen', async ({ page }) => {
  await fakeBrowser(page, { ios: true, push: false })
  await open(page, { viewer: true })
  await phoneSettings(page)
  await expect(page.getByText(L('viewerSettings.iphoneHint'))).toBeVisible()
  await expect(page.getByRole('button', { name: L('viewerSettings.enablePush') })).toHaveCount(0)
})

test('the host says how many phones have push, and offers it as a place to send', async ({ page }) => {
  await open(page, { viewer: false })
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'the host’s window')
  await page.evaluate(() => (location.hash = '#/settings?tab=notify'))
  await expect(page.getByText(L('settings.notify.pushHint', { n: 0 }))).toBeVisible()
  const push = page
    .getByRole('group', { name: L('settings.notify.whereFor', { name: L('common.processingEach') }) })
    .getByRole('button', { name: new RegExp(`^${L('settings.notify.channelPush')}`) })
  await push.click()
  await expect(push).toHaveAttribute('aria-pressed', 'true')
})
