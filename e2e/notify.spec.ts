// Notifications: the bell in the top bar (how many are new, and the list of those sent and to come), a notice popping
// up as it comes, and the choices: the host's (which notices are made) and each device's own (whether they pop up).
// The stand-in backend answers in the language the device said (src/dev/notify.ts), as the app does.
import type { Page } from '@playwright/test'
import { expect, open, test } from './lib'
import type { Notification } from '../src/types'
import { L, text } from './text'

const bell = (page: Page) => page.locator('[data-notify-bell]')

/** A notice sent by the host now. */
async function send(page: Page, n: Partial<Notification> = {}) {
  await page.evaluate((n) => {
    const at = Date.now() / 1000
    const notice = {
      id: 9,
      kind: 'altering',
      at,
      character: '冒險家',
      title: '加工完成：皮革',
      body: '冒險家・皮革加工',
      quiet: false,
      channels: ['app', 'remote'],
      failed: [],
      ...n,
    }
    ;(window as unknown as { __fixtureEmit: (k: string, p: unknown) => void }).__fixtureEmit('notify', notice)
  }, n)
}

test('the bell counts what is new, and opening it lists what was sent and what is to come', async ({ page }) => {
  await open(page)
  await expect(bell(page)).toHaveAccessibleName(L('notify.unreadTitle', { n: 4 }))
  await bell(page).click()
  const list = page.locator('[data-notify-list]')
  await expect(list.getByText(L('notice.altering.done', { item: '精鐵錠' }))).toBeVisible()
  await expect(list.getByText(L('notify.upcomingNotifications'))).toBeVisible()
  await expect(list.getByText(L('notice.weekly.title'))).toBeVisible()
  // Limited per account: told for the account, not a character, sent and to come.
  await expect(list.getByText(L('notice.barter.body', { who: L('notice.barter.accountWide'), list: '高級治療藥水、精鐵礦 ×5' }))).toBeVisible()
  await expect(list.locator('li', { hasText: L('notice.barter.title') + L('common.sep') + L('notice.barter.accountWide') })).toBeVisible()
  // Sent in quiet hours: listed, and marked.
  await expect(list.getByText(L('notify.quietSuffix'), { exact: false })).toBeVisible()
  await page.keyboard.press('Escape')
  // Seen now, also after a reload.
  await expect(bell(page)).toHaveAccessibleName(L('common.notifications'))
  await page.reload()
  await expect(bell(page)).toHaveAccessibleName(L('common.notifications'))
})

test('a notice pops up as it comes, and goes into the list', async ({ page }) => {
  await open(page)
  await expect(bell(page)).toHaveAccessibleName(L('notify.unreadTitle', { n: 4 }))
  await send(page)
  const toast = page.locator('[data-notify-toast]')
  // shortcut-ok(A2): an item's name from the test data, not a UI text.
  await expect(toast).toContainText(L('notice.altering.done', { item: '皮革' }))
  await expect(bell(page)).toHaveAccessibleName(L('notify.unreadTitle', { n: 5 }))
  await toast.getByRole('button', { name: L('common.close') }).click()
  await expect(toast).toHaveCount(0)
  // One of quiet hours is listed only.
  await send(page, { id: 10, title: L('notice.daily.title'), kind: 'daily', quiet: true })
  await expect(bell(page)).toHaveAccessibleName(L('notify.unreadTitle', { n: 6 }))
  await expect(toast).toHaveCount(0)
})

test('a viewer chooses for itself what pops up', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/settings?tab=notify'))
  await expect(page.getByRole('heading', { name: L('common.notifications') })).toBeVisible()
  // The host's rules are not here.
  await expect(page.getByRole('switch', { name: L('settings.notify.enable') })).toHaveCount(0)
  await page.getByRole('switch', { name: L('common.processingEach') }).click()
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('mmk.notify.prefs') ?? 'null'))).toEqual({
    toasts: true,
    muted: ['altering'],
  })
  await page.getByRole('button', { name: L('common.close') }).click()
  await send(page)
  await expect(bell(page)).toHaveAccessibleName(L('notify.unreadTitle', { n: 5 }))
  await expect(page.locator('[data-notify-toast]')).toHaveCount(0)
})

test('the host sets which notices are made, and when', async ({ page }) => {
  await open(page, { viewer: false })
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'the host’s window')
  await bell(page).click()
  await page.getByRole('button', { name: L('notify.settings') }).click()
  await expect(page.getByRole('heading', { name: L('common.notifications') })).toBeVisible()
  await expect(page.getByRole('switch', { name: L('settings.notify.enable') })).toHaveAttribute('aria-checked', 'true')
  await expect(page.getByRole('spinbutton', { name: L('settings.notify.minutesAhead', { name: L('common.dailyMissionsUnfinished') }) })).toHaveValue('60')
  await expect(page.getByRole('switch', { name: L('settings.notify.quiet') })).toHaveAttribute('aria-checked', 'false')
  // Where each kind goes: several at once; phone push is offered, with a note while no phone has turned it on.
  const where = page.getByRole('group', { name: L('settings.notify.whereFor', { name: L('common.processingEach') }) })
  const place = (name: string) => where.getByRole('button', { name: new RegExp('^' + name) })
  const lit = async (names: string[]) => {
    for (const n of [L('settings.notify.channelApp'), L('settings.notify.channelRemote'), L('settings.notify.channelNative'), L('settings.notify.channelPush')])
      await expect(place(n)).toHaveAttribute('aria-pressed', String(names.includes(n)))
  }
  await lit([L('settings.notify.channelApp'), L('settings.notify.channelRemote')])
  await expect(place(L('settings.notify.channelPush'))).toHaveAttribute('title', new RegExp(L('settings.notify.noPhone')))
  await expect(place(L('settings.notify.channelPush'))).toBeEnabled()
  await place(L('settings.notify.channelNative')).click()
  await place(L('settings.notify.channelRemote')).click()
  await lit([L('settings.notify.channelApp'), L('settings.notify.channelNative')])
  await expect(place(L('settings.notify.channelNative'))).toHaveAccessibleName(L('settings.notify.channelNative'))
  // A try pops up here (the app's window), and is not kept in the list (all were seen on opening it).
  await page.getByRole('button', { name: L('settings.notify.test') }).click()
  await expect(page.locator('[data-notify-toast]')).toContainText(L('notice.test.body'))
  await expect(bell(page)).toHaveAccessibleName(L('common.notifications'))
  // None: the kind is off, and so is its lead time.
  for (const n of [L('settings.notify.channelApp'), L('settings.notify.channelNative')]) await place(n).click()
  await lit([])
  await expect(page.getByRole('spinbutton', { name: L('settings.notify.minutesAhead', { name: L('common.processingEach') }) })).toBeDisabled()
  // The queue's own notice (all of a facility's works done) is its own setting: still on, with its own lead time.
  const queue = page.getByRole('group', { name: L('settings.notify.whereFor', { name: L('common.processingAll') }) })
  await expect(queue.getByRole('button', { name: new RegExp(`^${L('settings.notify.channelApp')}`) })).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByRole('spinbutton', { name: L('settings.notify.minutesAhead', { name: L('common.processingAll') }) })).toBeEnabled()
})

test('a notice sent only to the app’s window does not pop up on a remote-view page', async ({ page }) => {
  await open(page, { viewer: true })
  await send(page, { channels: ['app', 'native'] })
  await expect(bell(page)).toHaveAccessibleName(L('notify.unreadTitle', { n: 5 }))
  await expect(page.locator('[data-notify-toast]')).toHaveCount(0)
})

test('notices come in the device’s own language', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('mmk.lang', JSON.stringify('ja')))
  await open(page, { viewer: true })
  await bell(page).click()
  const list = page.locator('[data-notify-list]')
  await expect(list.getByText(text('ja', 'notice.altering.done', { item: '精鉄インゴット' }))).toBeVisible()
  await expect(list.getByText(text('ja', 'notify.upcomingNotifications'))).toBeVisible()
})

test('a try that fails is said in the status bar, not as sent, until dismissed', async ({ page }) => {
  await open(page, { viewer: false })
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'the host’s window')
  await page.evaluate(() => (location.hash = '#/settings?tab=notify'))
  await expect(page.getByRole('heading', { name: L('common.notifications') })).toBeVisible()
  const problem = page.locator('[data-problem]')
  await expect(problem).toHaveCount(0)
  await page.evaluate(() => ((window as unknown as { __fixtureFail: string[] }).__fixtureFail = ['notify_try']))
  await page.getByRole('button', { name: L('settings.notify.test') }).click()
  await expect(problem).toContainText(L('status.actionFailed', { message: 'fixture: notify_try failed' }))
  await expect(problem).toHaveAttribute('role', 'alert')
  await expect(page.getByText(L('settings.notify.sent'))).toHaveCount(0)
  await expect(page.locator('[data-notify-toast]')).toHaveCount(0)
  await problem.getByRole('button', { name: L('common.close') }).click()
  await expect(problem).toHaveCount(0)
  // Working again: sent, and nothing in the bar.
  await page.evaluate(() => ((window as unknown as { __fixtureFail: string[] }).__fixtureFail = []))
  await page.getByRole('button', { name: L('settings.notify.test') }).click()
  await expect(page.locator('[data-notify-toast]')).toContainText(L('notice.test.body'))
  await expect(problem).toHaveCount(0)
})

test('a notice not delivered somewhere says where, in the list', async ({ page }) => {
  await open(page)
  await send(page, { channels: ['app', 'push'], failed: ['push'] })
  await bell(page).click()
  const list = page.locator('[data-notify-list]')
  await expect(list.locator('[data-undelivered]')).toHaveCount(1)
  await expect(list.locator('[data-undelivered]')).toHaveText(
    L('notify.notDeliveredTo', { channels: L('settings.notify.channelPush') }),
  )
})

test('a try that does not reach every channel says which, not as sent', async ({ page }) => {
  await open(page, { viewer: false, notifyFails: ['app'] })
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'the host’s window')
  await page.evaluate(() => (location.hash = '#/settings?tab=notify'))
  await expect(page.getByRole('heading', { name: L('common.notifications') })).toBeVisible()
  await page.getByRole('button', { name: L('settings.notify.test') }).click()
  await expect(page.locator('[data-problem]')).toContainText(
    L('notify.notDeliveredTo', { channels: L('settings.notify.channelApp') }),
  )
  await expect(page.getByText(L('settings.notify.sent'))).toHaveCount(0)
})
