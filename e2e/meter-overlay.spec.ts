// The damage ranking panel over the game (src/overlay/MeterApp.vue; on the page of src/overlay/StageApp.vue): the best first, ours
// marked, a bar for each as long as its damage against the best one's; placed with a handle, pinned without.
import type { Page } from '@playwright/test'
import { expect, test } from './lib'
import type { Ranking } from '../src/types'

const view: Ranking = {
  id: 1,
  duration: 75,
  dps: 123456,
  total: 9259200,
  rows: [
    { name: '甲', job: null, total: 5000000, mine: true, pet: false },
    { name: '乙', job: null, total: 2500000, mine: false, pet: false },
    { name: '', job: null, total: 500000, mine: false, pet: true },
  ],
}

const send = async (page: Page, v: Ranking) => {
  await page.waitForFunction(() => '__fixtureEmit' in window && (window as unknown as { __overlayReady?: boolean }).__overlayReady)
  await page.evaluate(
    (v) => (window as unknown as { __fixtureEmit: (k: string, p: unknown) => void }).__fixtureEmit('ranking', v),
    v,
  )
}

test('the ranking lists the best first with bars by damage, then pins', async ({ page }) => {
  await page.goto('/?fixture=102&overlayOn=meter#/overlay/stage')
  await expect(page.locator('[data-panel="meter"] [data-overlay-handle]')).toBeVisible()
  await send(page, view)
  const rows = page.locator('[data-meter-row]')
  await expect(rows).toHaveCount(3)
  await expect(rows.first()).toContainText('甲')
  // The bar of the second is half the first's.
  const w = async (i: number) => (await rows.nth(i).locator('div').first().boundingBox())!.width
  const [a, b] = [await w(0), await w(1)]
  expect(b / a).toBeGreaterThan(0.45)
  expect(b / a).toBeLessThan(0.55)

  // Pinning does not move the ranking (the handle is under it; the panel keeps its top).
  const top = (await rows.first().boundingBox())!.y
  await page.locator('[data-panel="meter"] [data-overlay-pin]').click()
  await expect(page.locator('[data-panel="meter"] [data-overlay-handle]')).toHaveCount(0)
  expect((await rows.first().boundingBox())!.y).toBe(top)
  await expect(rows).toHaveCount(3)
})
