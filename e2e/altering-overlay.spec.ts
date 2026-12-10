// The altering panel over the game (src/overlay/AlteringApp.vue; on the page of src/overlay/StageApp.vue): each facility
// making something with its time left in all and the work being made; placed with a handle, pinned without.
import { expect, test } from './lib'
import { L, pattern } from './text'

test('the altering window lists the facilities making something, then pins', async ({ page }) => {
  await page.goto('/?fixture=102&overlayOn=altering#/overlay/stage')
  await page.waitForFunction(() => (window as unknown as { __overlayReady?: boolean }).__overlayReady)
  await expect(page.locator('[data-panel="altering"] [data-overlay-handle]')).toBeVisible()
  // The made-up queues: metal, wood and leather are making something.
  const facilities = page.locator('[data-altering-facility]')
  await expect(facilities).toHaveCount(3)
  await expect(facilities.first()).toContainText(L('altering.metalProcessing'))
  await expect(facilities.first().locator('[data-total]')).toContainText(pattern('altering.allDoneIn', {}, '2:59:\\d\\d'))
  await expect(facilities.first().locator('[data-making]')).toHaveCount(1)

  // Pinning does not move the list (the handle is under it; the panel keeps its top).
  const top = (await facilities.first().boundingBox())!.y
  await page.locator('[data-panel="altering"] [data-overlay-pin]').click()
  await expect(page.locator('[data-panel="altering"] [data-overlay-handle]')).toHaveCount(0)
  expect((await facilities.first().boundingBox())!.y).toBe(top)
  await expect(facilities).toHaveCount(3)
})
