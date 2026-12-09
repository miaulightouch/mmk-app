// A viewer's settings page (the phone's remote view): its own display preferences, kept on the device, applied
// at once, and not the host's. Phone-sized projects open the page as a viewer (e2e/lib.ts); the others add &viewer.
import { expect, open, test } from './lib'

test('a viewer has display settings of its own', async ({ page }) => {
  await open(page)
  const viewer = await page.evaluate(() => new URLSearchParams(location.search).has('viewer'))
  test.skip(!viewer, 'only a viewer has this page')
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('heading', { name: '顯示' })).toBeVisible()
  // The app's own settings are not here: the tabs are this device's.
  await expect(page.getByRole('tab', { name: '顯示' })).toBeVisible()
  await expect(page.getByRole('tab', { name: '擷取' })).toHaveCount(0)
  await expect(page.getByRole('switch', { name: '主機設定' })).toHaveCount(0)
  await expect(page.getByRole('button', { name: '儲存' })).toHaveCount(0)

  await page.getByRole('tab', { name: '戰鬥' }).click()
  const pets = page.getByRole('switch', { name: '列出寵物' })
  const was = await pets.getAttribute('aria-checked')
  await pets.click()
  await expect(pets).not.toHaveAttribute('aria-checked', was ?? '')
  // Kept on this device, and again after a reload.
  expect(await page.evaluate(() => localStorage.getItem('mmk.showPets'))).toBe(was === 'true' ? 'false' : 'true')
  await page.reload()
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: '戰鬥' }).click()
  await expect(page.getByRole('switch', { name: '列出寵物' })).not.toHaveAttribute('aria-checked', was ?? '')

  await page.getByRole('button', { name: '關閉' }).click()
  await expect.poll(() => page.evaluate(() => location.hash)).not.toBe('#/settings')
})

test('a viewer can open the QR scanner again, and take a pasted link instead', async ({ page }) => {
  await open(page)
  const viewer = await page.evaluate(() => new URLSearchParams(location.search).has('viewer'))
  test.skip(!viewer, 'only a viewer has this page')
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: '連線' }).click()
  await page.getByRole('button', { name: '掃描' }).click()
  const dialog = page.getByRole('dialog', { name: '重新掃描 QR code' })
  await expect(dialog).toBeVisible()
  // No camera here: the reason is shown (once it is, it cannot replace what comes next), and a link that is not the host's is refused.
  await expect(dialog.getByRole('alert')).toBeVisible()
  await dialog.getByRole('textbox', { name: '貼上連結' }).fill('hello')
  await dialog.getByRole('button', { name: '使用' }).click()
  await expect(dialog.getByRole('alert')).toHaveText('這不是 MMK 的連結。')
  await dialog.getByRole('button', { name: '取消' }).click()
  await expect(dialog).toHaveCount(0)
})
