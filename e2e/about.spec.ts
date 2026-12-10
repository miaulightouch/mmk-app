// The about page lists the build the host runs: its version, commit and core. A viewer is shown the host's, on
// its own settings page (whatever its key) and in the host's settings page where it has the admin key, and says so
// when its own page is of an older build.
import { expect, open, test } from './lib'
import { L } from './text'

test('the host lists its version, commit and core', async ({ page }) => {
  await open(page)
  test.skip(await page.evaluate(() => new URLSearchParams(location.search).has('viewer')), 'a viewer is the next test')
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: L('common.about') }).click()
  await expect(page.getByText('v0.0.0-fixture')).toBeVisible()
  await expect(page.getByText(L('build.core'), { exact: true })).toBeVisible()
  await expect(page.getByText('v1.0.0')).toBeVisible()
  // This page is the host's own build.
  await expect(page.getByText(L('build.pageBuild'))).toHaveCount(0)
})

test('a viewer without the admin key sees the host build on its own settings page', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: L('common.about') }).click()
  await expect(page.getByRole('heading', { name: L('common.aboutMmk') })).toBeVisible()
  await expect(page.getByText('v0.0.0-fixture')).toBeVisible()
  await expect(page.getByText('v1.0.0')).toBeVisible()
  await expect(page.getByText(L('build.pageBuild'))).toHaveCount(0)
})

test('a viewer page older than its host says so', async ({ page }) => {
  await open(page, { viewer: true, oldui: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: L('common.about') }).click()
  await expect(page.getByText(L('build.pageBuild'))).toBeVisible()
  await expect(page.getByText('0000000')).toBeVisible()
})

test('a viewer with the admin key sees the build in the host settings too', async ({ page }) => {
  await open(page, { viewer: true, hostSettings: true })
  await page.evaluate(() => (location.hash = '#/host-settings'))
  await page.getByRole('tab', { name: L('common.about') }).click()
  await expect(page.getByText('v0.0.0-fixture')).toBeVisible()
  await expect(page.getByText('v1.0.0')).toBeVisible()
  await expect(page.getByText(L('build.pageBuild'))).toHaveCount(0)
})
