// The settings page: saving stays on the page, in the tab it was in, and says it saved.
import { expect, open, test } from './lib'

test('saving keeps the settings open', async ({ page }) => {
  await open(page)
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'viewers have no settings')
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: '視窗' }).click()
  const toggle = page.getByRole('switch').first()
  const was = await toggle.getAttribute('aria-checked')
  await toggle.click()
  await page.getByRole('button', { name: '儲存' }).click()
  await expect(page.getByRole('status').filter({ hasText: '已儲存' })).toBeVisible()
  expect(await page.evaluate(() => location.hash)).toBe('#/settings')
  await expect(page.getByRole('tab', { name: '視窗' })).toHaveAttribute('aria-selected', 'true')
  await expect(toggle).not.toHaveAttribute('aria-checked', was ?? '')
  // Changed again: no longer saved.
  await toggle.click()
  await expect(page.getByRole('status').filter({ hasText: '已儲存' })).toHaveCount(0)
  await page.getByRole('button', { name: '關閉' }).click()
  await expect.poll(() => page.evaluate(() => location.hash)).not.toBe('#/settings')
})
