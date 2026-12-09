// A page's loose status line (when its data was updated, how much is saved) sits in the header, at its right, whole
// and inside the window, and nothing is left under the page: the same on every page that has one.
import { expect, open, test } from './lib'

for (const [hash, sel] of [
  ['#/progress', '[data-updated]'],
  ['#/altering', '[data-updated]'],
  ['#/guild-chat', '[data-total]'],
] as const) {
  test(`page meta in the header: ${hash}`, async ({ page }) => {
    await open(page)
    await page.evaluate((h) => (location.hash = h), hash)
    const meta = page.locator(`header ${sel}`)
    await expect(meta).toHaveCount(1)
    await expect(page.locator(`main ${sel}`)).toHaveCount(0)
    const vw = page.viewportSize()!.width
    const b = (await meta.boundingBox())!
    const h = (await page.locator('header.topbar').boundingBox())!
    expect(b.x, 'cut off at the left').toBeGreaterThanOrEqual(0)
    expect(b.x + b.width, 'past the window').toBeLessThanOrEqual(vw + 0.5)
    expect(b.x, 'not at the right half').toBeGreaterThan(vw / 2 - 20)
    expect(b.y + b.height, 'outside the header').toBeLessThanOrEqual(h.y + h.height + 0.5)
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), 'page scrolls sideways').toBe(
      0,
    )
  })
}
