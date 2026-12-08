// The altering page on made-up queues (src/dev/progress.ts): the facilities making something, each work with its ring,
// percent and time left counting down; the facility's time left in all; the idle ones named in one line.
import { expect, open, test } from './lib'

test('altering: each work with how far it is and the time it has left', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/altering'))

  const facilities = page.locator('[data-facility]')
  await expect(facilities).toHaveCount(2)
  const metal = facilities.first()
  await expect(metal.locator('[data-work]')).toHaveCount(3)
  // One done (its result to take), one half made, one not started.
  await expect(metal.locator('[data-work][data-done]')).toHaveCount(1)
  await expect(metal.locator('[data-done] [data-left]')).toHaveText('可領取')
  await expect(metal.locator('[data-percent]')).toHaveText(['100%', '50%', '0%'])
  await expect(metal.locator('[data-total]')).toContainText(/全部完成 2:59:\d\d/)
  // Leather as a recording told it: three done, the fourth at 45%, two waiting.
  const leather = facilities.nth(1)
  await expect(leather.locator('[data-percent]')).toHaveText(['100%', '100%', '100%', '45%', '0%', '0%'])
  await expect(leather.locator('[data-total]')).toContainText(/全部完成 10:53:\d\d/)
  await expect(page.locator('[data-idle]')).toContainText('閒置：木材加工設備、布料加工設備、藥品加工設備、食材加工設備')

  // The time left counts down by the second.
  const left = metal.locator('[data-work]').nth(1).locator('[data-left]')
  const before = await left.innerText()
  await expect(left).not.toHaveText(before, { timeout: 3000 })

  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)

  // A character with none told yet.
  await page.getByRole('button', { name: '小號' }).click()
  await expect(page.locator('[data-empty]')).toContainText('還沒有這個角色的加工資料')
})
