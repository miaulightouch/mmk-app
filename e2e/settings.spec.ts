// The settings page: saving stays on the page, in the tab it was in, and says it saved.
import { expect, open, test } from './lib'

test('saving keeps the settings open', async ({ page }) => {
  await open(page)
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'viewers have no settings')
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: '顯示' }).click()
  const toggle = page.getByRole('switch', { name: '啟動時收進系統匣' })
  const was = await toggle.getAttribute('aria-checked')
  await toggle.click()
  await page.getByRole('button', { name: '儲存' }).click()
  await expect(page.getByRole('status').filter({ hasText: '已儲存' })).toBeVisible()
  expect(await page.evaluate(() => location.hash)).toBe('#/settings')
  await expect(page.getByRole('tab', { name: '顯示' })).toHaveAttribute('aria-selected', 'true')
  await expect(toggle).not.toHaveAttribute('aria-checked', was ?? '')
  // Changed again: no longer saved.
  await toggle.click()
  await expect(page.getByRole('status').filter({ hasText: '已儲存' })).toHaveCount(0)
  await page.getByRole('button', { name: '關閉' }).click()
  await expect.poll(() => page.evaluate(() => location.hash)).not.toBe('#/settings')
})

test('the extension tab: the load setting’s text stops short of its switch', async ({ page }) => {
  await open(page, { viewer: true, hostSettings: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('switch', { name: '主機設定' }).click()
  await page.getByRole('tab', { name: '擴充元件' }).click()
  // The long folder path in the first row's text ran under its switch.
  const first = page.locator('label', { hasText: '載入擴充元件' })
  const hint = (await first.locator('small').boundingBox())!
  const sw = (await first.getByRole('switch').boundingBox())!
  expect(hint.x + hint.width).toBeLessThanOrEqual(sw.x)
  expect(await first.locator('small').evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true)
  const row = page.locator('[data-extension-row]')
  await expect(row).toBeVisible()
  const box = (await row.boundingBox())!
  for (const el of await row.locator('span, button, div').all()) {
    const b = await el.boundingBox()
    if (b) expect(b.x + b.width).toBeLessThanOrEqual(box.x + box.width + 1)
  }
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
})
