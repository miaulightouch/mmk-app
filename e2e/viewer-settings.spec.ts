// A viewer's settings page (the phone's remote view): its own display preferences, kept on the device, applied
// at once, and not the host's. Phone-sized projects open the page as a viewer (e2e/lib.ts); the others add &viewer.
import { expect, open, test } from './lib'
import { L } from './text'

test('a viewer has display settings of its own', async ({ page }) => {
  await open(page)
  const viewer = await page.evaluate(() => new URLSearchParams(location.search).has('viewer'))
  test.skip(!viewer, 'only a viewer has this page')
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('heading', { name: L('common.display') })).toBeVisible()
  // The app's own settings are not here: the tabs are this device's.
  await expect(page.getByRole('tab', { name: L('common.display') })).toBeVisible()
  await expect(page.getByRole('tab', { name: L('settings.tab.capture') })).toHaveCount(0)
  await expect(page.getByRole('switch', { name: L('common.hostSettings') })).toHaveCount(0)
  await expect(page.getByRole('button', { name: L('settings.general.save') })).toHaveCount(0)

  await page.getByRole('tab', { name: L('common.combat') }).click()
  const pets = page.getByRole('switch', { name: L('settings.fights.showPets') })
  const was = await pets.getAttribute('aria-checked')
  await pets.click()
  await expect(pets).not.toHaveAttribute('aria-checked', was ?? '')
  // Kept on this device, and again after a reload.
  expect(await page.evaluate(() => localStorage.getItem('mmk.showPets'))).toBe(was === 'true' ? 'false' : 'true')
  await page.reload()
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: L('common.combat') }).click()
  await expect(page.getByRole('switch', { name: L('settings.fights.showPets') })).not.toHaveAttribute('aria-checked', was ?? '')

  await page.getByRole('button', { name: L('common.close') }).click()
  await expect.poll(() => page.evaluate(() => location.hash)).not.toBe('#/settings')
})

test('a viewer can open the QR scanner again, and take a pasted link instead', async ({ page }) => {
  await open(page)
  const viewer = await page.evaluate(() => new URLSearchParams(location.search).has('viewer'))
  test.skip(!viewer, 'only a viewer has this page')
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: L('viewerSettings.connection') }).click()
  await page.getByRole('button', { name: L('viewerSettings.scan') }).click()
  const dialog = page.getByRole('dialog', { name: L('common.scanQrCodeAgain') })
  await expect(dialog).toBeVisible()
  // No camera here: the reason is shown (once it is, it cannot replace what comes next), and a link that is not the host's is refused.
  await expect(dialog.getByRole('alert')).toBeVisible()
  await dialog.getByRole('textbox', { name: L('scan.pasteLink') }).fill('hello')
  await dialog.getByRole('button', { name: L('common.use') }).click()
  await expect(dialog.getByRole('alert')).toHaveText(L('scan.notMmkLink'))
  await dialog.getByRole('button', { name: L('common.cancel') }).click()
  await expect(dialog).toHaveCount(0)
})
