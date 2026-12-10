// Notifications: the bell in the top bar (how many are new, and the list of those sent and to come), a notice popping
// up as it comes, and the choices: the host's (which notices are made) and each device's own (whether they pop up).
// The stand-in backend answers in the language the device said (src/dev/notify.ts), as the app does.
import type { Page } from '@playwright/test'
import { expect, open, test } from './lib'
import type { Notification } from '../src/types'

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
  await expect(bell(page)).toHaveAccessibleName('通知（4 則未讀）')
  await bell(page).click()
  const list = page.locator('[data-notify-list]')
  await expect(list.getByText('加工完成：精鐵錠')).toBeVisible()
  await expect(list.getByText('未來通知')).toBeVisible()
  await expect(list.getByText('每週任務還沒完成')).toBeVisible()
  // Limited per account: told for the account, not a character, sent and to come.
  await expect(list.getByText('帳號共用：高級治療藥水、精鐵礦 ×5')).toBeVisible()
  await expect(list.locator('li', { hasText: '以物易物：可以再買了・帳號共用' })).toBeVisible()
  // Sent in quiet hours: listed, and marked.
  await expect(list.getByText(/（安靜時段）/)).toBeVisible()
  await page.keyboard.press('Escape')
  // Seen now, also after a reload.
  await expect(bell(page)).toHaveAccessibleName('通知')
  await page.reload()
  await expect(bell(page)).toHaveAccessibleName('通知')
})

test('a notice pops up as it comes, and goes into the list', async ({ page }) => {
  await open(page)
  await expect(bell(page)).toHaveAccessibleName('通知（4 則未讀）')
  await send(page)
  const toast = page.locator('[data-notify-toast]')
  await expect(toast).toContainText('加工完成：皮革')
  await expect(bell(page)).toHaveAccessibleName('通知（5 則未讀）')
  await toast.getByRole('button', { name: '關閉' }).click()
  await expect(toast).toHaveCount(0)
  // One of quiet hours is listed only.
  await send(page, { id: 10, title: '每日任務還沒完成', kind: 'daily', quiet: true })
  await expect(bell(page)).toHaveAccessibleName('通知（6 則未讀）')
  await expect(toast).toHaveCount(0)
})

test('a viewer chooses for itself what pops up', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/settings?tab=notify'))
  await expect(page.getByRole('heading', { name: '通知' })).toBeVisible()
  // The host's rules are not here.
  await expect(page.getByRole('switch', { name: '啟用通知' })).toHaveCount(0)
  await page.getByRole('switch', { name: '加工單件完成' }).click()
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('mmk.notify.prefs') ?? 'null'))).toEqual({
    toasts: true,
    muted: ['altering'],
  })
  await page.getByRole('button', { name: '關閉' }).click()
  await send(page)
  await expect(bell(page)).toHaveAccessibleName('通知（5 則未讀）')
  await expect(page.locator('[data-notify-toast]')).toHaveCount(0)
})

test('the host sets which notices are made, and when', async ({ page }) => {
  await open(page, { viewer: false })
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'the host’s window')
  await bell(page).click()
  await page.getByRole('button', { name: '通知設定' }).click()
  await expect(page.getByRole('heading', { name: '通知' })).toBeVisible()
  await expect(page.getByRole('switch', { name: '啟用通知' })).toHaveAttribute('aria-checked', 'true')
  await expect(page.getByRole('spinbutton', { name: '每日任務未完成：提前幾分鐘' })).toHaveValue('60')
  await expect(page.getByRole('switch', { name: '安靜時段' })).toHaveAttribute('aria-checked', 'false')
  // Where each kind goes: several at once; phone push is offered, with a note while no phone has turned it on.
  const where = page.getByRole('group', { name: '加工單件完成：通知到哪裡' })
  const place = (name: string) => where.getByRole('button', { name: new RegExp('^' + name) })
  const lit = async (names: string[]) => {
    for (const n of ['APP 通知', '遠端檢視通知', 'Windows 通知', '手機推播'])
      await expect(place(n)).toHaveAttribute('aria-pressed', String(names.includes(n)))
  }
  await lit(['APP 通知', '遠端檢視通知'])
  await expect(place('手機推播')).toHaveAttribute('title', /尚無手機啟用/)
  await expect(place('手機推播')).toBeEnabled()
  await place('Windows 通知').click()
  await place('遠端檢視通知').click()
  await lit(['APP 通知', 'Windows 通知'])
  await expect(place('Windows 通知')).toHaveAccessibleName('Windows 通知')
  // A try pops up here (the app's window), and is not kept in the list (all were seen on opening it).
  await page.getByRole('button', { name: '試發' }).click()
  await expect(page.locator('[data-notify-toast]')).toContainText('通知會像這樣顯示。')
  await expect(bell(page)).toHaveAccessibleName('通知')
  // None: the kind is off, and so is its lead time.
  for (const n of ['APP 通知', 'Windows 通知']) await place(n).click()
  await lit([])
  await expect(page.getByRole('spinbutton', { name: '加工單件完成：提前幾分鐘' })).toBeDisabled()
  // The queue's own notice (all of a facility's works done) is its own setting: still on, with its own lead time.
  const queue = page.getByRole('group', { name: '加工全部完成：通知到哪裡' })
  await expect(queue.getByRole('button', { name: /^APP 通知/ })).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByRole('spinbutton', { name: '加工全部完成：提前幾分鐘' })).toBeEnabled()
})

test('a notice sent only to the app’s window does not pop up on a remote-view page', async ({ page }) => {
  await open(page, { viewer: true })
  await send(page, { channels: ['app', 'native'] })
  await expect(bell(page)).toHaveAccessibleName('通知（5 則未讀）')
  await expect(page.locator('[data-notify-toast]')).toHaveCount(0)
})

test('notices come in the device’s own language', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('mmk.lang', JSON.stringify('ja')))
  await open(page, { viewer: true })
  await bell(page).click()
  const list = page.locator('[data-notify-list]')
  await expect(list.getByText('加工完了：精鉄インゴット')).toBeVisible()
  await expect(list.getByText('今後の通知')).toBeVisible()
})

test('a try that fails is said in the status bar, not as sent, until dismissed', async ({ page }) => {
  await open(page, { viewer: false })
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'the host’s window')
  await page.evaluate(() => (location.hash = '#/settings?tab=notify'))
  await expect(page.getByRole('heading', { name: '通知' })).toBeVisible()
  const problem = page.locator('[data-problem]')
  await expect(problem).toHaveCount(0)
  await page.evaluate(() => ((window as unknown as { __fixtureFail: string[] }).__fixtureFail = ['notify_try']))
  await page.getByRole('button', { name: '試發' }).click()
  await expect(problem).toHaveText(/失敗：fixture: notify_try failed/)
  await expect(problem).toHaveAttribute('role', 'alert')
  await expect(page.getByText('已發出')).toHaveCount(0)
  await expect(page.locator('[data-notify-toast]')).toHaveCount(0)
  await problem.getByRole('button', { name: '關閉' }).click()
  await expect(problem).toHaveCount(0)
  // Working again: sent, and nothing in the bar.
  await page.evaluate(() => ((window as unknown as { __fixtureFail: string[] }).__fixtureFail = []))
  await page.getByRole('button', { name: '試發' }).click()
  await expect(page.locator('[data-notify-toast]')).toContainText('通知會像這樣顯示。')
  await expect(problem).toHaveCount(0)
})

test('a notice not delivered somewhere says where, in the list', async ({ page }) => {
  await open(page)
  await send(page, { channels: ['app', 'push'], failed: ['push'] })
  await bell(page).click()
  const list = page.locator('[data-notify-list]')
  await expect(list.locator('[data-undelivered]')).toHaveCount(1)
  await expect(list.locator('[data-undelivered]')).toHaveText('未送達：手機推播')
})

test('a try that does not reach every channel says which, not as sent', async ({ page }) => {
  await open(page, { viewer: false, notifyFails: ['app'] })
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'the host’s window')
  await page.evaluate(() => (location.hash = '#/settings?tab=notify'))
  await expect(page.getByRole('heading', { name: '通知' })).toBeVisible()
  await page.getByRole('button', { name: '試發' }).click()
  await expect(page.locator('[data-problem]')).toHaveText(/未送達：APP 通知/)
  await expect(page.getByText('已發出')).toHaveCount(0)
})
