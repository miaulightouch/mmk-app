// A viewer where the host allows it (webSettings): its settings page links to the host's settings, the same page as
// the host's own, with what the app keeps for the host alone shown but not changeable.
import { expect, open, test } from './lib'

test('a viewer reaches the host settings only where the host allows it', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('heading', { name: '顯示' })).toBeVisible()
  await expect(page.getByRole('heading', { name: '主機設定' })).toHaveCount(0)
  // Not allowed: the page says so.
  await page.evaluate(() => (location.hash = '#/host-settings'))
  await expect(page.getByText('主機沒有開放遠端修改設定。')).toBeVisible()
  await expect(page.getByRole('button', { name: '儲存' })).toBeDisabled()
})

test('where allowed, the host settings are the host page, with the remote view and the like locked', async ({ page }) => {
  await open(page, { viewer: true, hostSettings: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('heading', { name: '主機設定' })).toBeVisible()
  await page.getByRole('button', { name: '開啟' }).click()
  await expect.poll(() => page.evaluate(() => location.hash)).toBe('#/host-settings')

  for (const name of ['擷取', '顯示', '視窗', '遠端檢視', '擴充', '關於']) await expect(page.getByRole('tab', { name })).toBeVisible()
  // The remote view's own settings are there, and cannot be changed from here.
  await page.getByRole('tab', { name: '遠端檢視' }).click()
  await expect(page.getByText('這一頁只能在主機上修改。')).toBeVisible()
  for (const name of ['讓其他裝置查看', '允許遠端修改設定']) await expect(page.getByRole('switch', { name })).toBeDisabled()
  await page.getByRole('tab', { name: '擷取' }).click()
  await expect(page.getByRole('combobox', { name: '網路卡' })).toBeDisabled()

  // A setting of the host's is saved, and says so.
  await page.getByRole('tab', { name: '視窗' }).click()
  const toggle = page.getByRole('switch').first()
  const was = await toggle.getAttribute('aria-checked')
  await toggle.click()
  await page.getByRole('button', { name: '儲存' }).click()
  await expect(page.getByRole('status').filter({ hasText: '已儲存' })).toBeVisible()
  await expect(toggle).not.toHaveAttribute('aria-checked', was ?? '')
})
