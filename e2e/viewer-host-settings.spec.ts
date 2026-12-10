// A viewer with the admin key: its settings page links to the host's settings, the same page as
// the host's own, with what the app keeps for the host alone shown but not changeable.
import { expect, open, test } from './lib'
import { L } from './text'

test('a viewer reaches the host settings only with the admin key', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('heading', { name: L('common.display') })).toBeVisible()
  await expect(page.getByRole('switch', { name: L('common.hostSettings') })).toHaveCount(0)
  // Not allowed: the page says so.
  await page.evaluate(() => (location.hash = '#/host-settings'))
  await expect(page.getByText(L('settings.general.adminOnly'))).toBeVisible()
  await expect(page.getByRole('button', { name: L('settings.general.save') })).toBeDisabled()
})

test('where allowed, the host settings are the host page, with the remote view and the like locked', async ({
  page,
}) => {
  await open(page, { viewer: true, hostSettings: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  // The mode switch goes to the host's settings and back.
  const mode = page.getByRole('switch', { name: L('common.hostSettings') })
  await expect(mode).toHaveAttribute('aria-checked', 'false')
  await mode.click()
  await expect.poll(() => page.evaluate(() => location.hash)).toBe('#/host-settings')
  await expect(page.getByRole('switch', { name: L('common.hostSettings') })).toHaveAttribute('aria-checked', 'true')

  for (const name of [L('settings.tab.capture'), L('common.display'), L('common.combat'), L('common.progress'), L('common.character'), L('settings.tab.remote'), L('common.extensionComponents'), L('common.about')])
    await expect(page.getByRole('tab', { name })).toBeVisible()
  // The remote view's own settings are there, and cannot be changed from here.
  await page.getByRole('tab', { name: L('settings.tab.remote') }).click()
  await expect(page.getByText(L('settings.general.hostOnly'))).toBeVisible()
  for (const name of [L('settings.remote.enable'), L('settings.remote.admin')]) await expect(page.getByRole('switch', { name })).toBeDisabled()
  await page.getByRole('tab', { name: L('settings.tab.capture') }).click()
  await expect(page.getByRole('button', { name: L('settings.capture.nicChoose') })).toBeDisabled()

  // A setting of the host's is saved, and says so.
  await page.getByRole('tab', { name: L('common.display') }).click()
  const toggle = page.getByRole('switch', { name: L('settings.general.startInTray') })
  const was = await toggle.getAttribute('aria-checked')
  await toggle.click()
  await page.getByRole('button', { name: L('settings.general.save') }).click()
  await expect(page.getByRole('status').filter({ hasText: L('settings.general.saved') })).toBeVisible()
  await expect(toggle).not.toHaveAttribute('aria-checked', was ?? '')

  // And back to this device's own settings.
  await page.getByRole('switch', { name: L('common.hostSettings') }).click()
  await expect.poll(() => page.evaluate(() => location.hash)).toBe('#/settings')
  await expect(page.getByRole('tab', { name: L('settings.tab.capture') })).toHaveCount(0)
})
