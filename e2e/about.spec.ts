// The about page lists the build the host runs: its version, commit and decoder. A viewer is shown the host's
// (the page is the host's own, with the rest of it locked), and says so when its own page is of an older build.
import { expect, open, test } from './lib'

test('the host lists its version, commit and decoder', async ({ page }) => {
  await open(page)
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'a viewer is the next test')
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: '關於' }).click()
  await expect(page.getByText('v0.0.0-fixture')).toBeVisible()
  await expect(page.getByText('v1.0.0')).toBeVisible()
  await expect(page.getByText('契約 1.13')).toBeVisible()
  // This page is the host's own build.
  await expect(page.getByText('這個頁面的建置')).toHaveCount(0)
})

test('a viewer sees the same, in the locked page, and when its own page is older', async ({ page }) => {
  await open(page, { viewer: true, hostSettings: true })
  await page.evaluate(() => (location.hash = '#/host-settings'))
  await page.getByRole('tab', { name: '關於' }).click()
  await expect(page.getByText('v0.0.0-fixture')).toBeVisible()
  await expect(page.getByText('v1.0.0')).toBeVisible()
  await expect(page.getByText('契約 1.13')).toBeVisible()
  await expect(page.getByText('這個頁面的建置')).toHaveCount(0)

  await open(page, { viewer: true, hostSettings: true, oldui: true })
  await page.evaluate(() => (location.hash = '#/host-settings'))
  await page.getByRole('tab', { name: '關於' }).click()
  await expect(page.getByText('這個頁面的建置')).toBeVisible()
  await expect(page.getByText('0000000')).toBeVisible()
})
