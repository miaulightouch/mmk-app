// The altering page on made-up queues (src/dev/progress.ts): the facilities making something, each work with its ring,
// percent and time left (counting down for the one being made, its own length for one waiting); the facility's time
// left in all; the idle ones named in one line.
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
  await expect(page.locator('[data-idle]')).toContainText(
    '閒置：木材加工設備、布料加工設備、藥品加工設備、食材加工設備',
  )

  // Only the work being made counts down; the one waiting its turn shows its own length (2 h, not counting the hour
  // left of the one before it) and stays put; the facility's time left in all counts down too.
  await expect(metal.locator('[data-left][data-making]')).toHaveCount(1)
  const left = metal.locator('[data-work]').nth(1).locator('[data-left]')
  await expect(left).toHaveAttribute('data-making')
  await expect(left).toHaveText(/^0:59:\d\d$/)
  const waiting = metal.locator('[data-work]').nth(2).locator('[data-left]')
  await expect(waiting).toHaveText('2:00:00')
  await expect(leather.locator('[data-left]')).toHaveText([
    '可領取',
    '可領取',
    '可領取',
    /^3:2[78]:\d\d$/,
    '6:20:00',
    '1:05:00',
  ])
  const before = await left.innerText()
  const total = metal.locator('[data-total]')
  const totalBefore = await total.innerText()
  await expect(left).not.toHaveText(before, { timeout: 3000 })
  await expect(total).not.toHaveText(totalBefore, { timeout: 3000 })
  await expect(waiting).toHaveText('2:00:00')

  // Six works to a row at every size, each time left whole (not cut off).
  const tops = await leather.locator('[data-work]').evaluateAll((ws) => ws.map((w) => w.getBoundingClientRect().top))
  expect(new Set(tops).size, 'leather works on one row').toBe(1)
  const cut = await page
    .locator('[data-left]')
    .evaluateAll((ls) => ls.filter((l) => l.scrollWidth > l.clientWidth).map((l) => l.textContent))
  expect(cut, 'time left cut off').toEqual([])

  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)

  // A character with none told yet.
  await page.getByRole('button', { name: '小號' }).click()
  await expect(page.locator('[data-empty]')).toContainText('還沒有這個角色的加工資料')
})
