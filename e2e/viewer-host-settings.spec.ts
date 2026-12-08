// A viewer where the host allows it (webSettings): its settings page links to the host's settings, which show what is
// safe to change from another device and leave the remote view, the adapter, the recordings and the extensions out.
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

test('where allowed, the host settings leave out what could lock the viewer out', async ({ page }) => {
  await open(page, { viewer: true, hostSettings: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('heading', { name: '主機設定' })).toBeVisible()
  await page.getByRole('button', { name: '開啟' }).click()
  await expect.poll(() => page.evaluate(() => location.hash)).toBe('#/host-settings')

  await expect(page.getByRole('tab', { name: '擷取' })).toBeVisible()
  await expect(page.getByRole('tab', { name: '視窗' })).toBeVisible()
  for (const name of ['遠端檢視', '擴充', '關於']) await expect(page.getByRole('tab', { name })).toHaveCount(0)
  await expect(page.getByText('網路卡')).toHaveCount(0)

  // A setting of the host's is saved, and says so.
  await page.getByRole('tab', { name: '視窗' }).click()
  const toggle = page.getByRole('switch').first()
  const was = await toggle.getAttribute('aria-checked')
  await toggle.click()
  await page.getByRole('button', { name: '儲存' }).click()
  await expect(page.getByRole('status').filter({ hasText: '已儲存' })).toBeVisible()
  await expect(toggle).not.toHaveAttribute('aria-checked', was ?? '')
})
