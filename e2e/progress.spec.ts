// The daily and weekly missions page on made-up missions (src/dev/progress.ts): both lists whole, nothing wider than
// the page, and a character last played before the reset shown as started over; missions needing a membership marked,
// dimmed while the account has none, and left out on asking (a switch, shown while the account lacks one); when it was heard in the top bar, and no fight field or replay bar (not a page about fights).
import { expect, open, test } from './lib'

test('daily and weekly missions', async ({ page }, info) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/progress'))
  const daily = page.locator('[data-kind=daily]')
  const weekly = page.locator('[data-kind=weekly]')
  await expect(daily.locator('[data-mission]')).toHaveCount(10)
  await expect(weekly.locator('[data-mission]')).toHaveCount(12)
  // Rewards taken: dimmed, their counts kept.
  await expect(daily.locator('[data-rewarded]')).toHaveCount(4)
  await expect(daily.getByText('已重置')).toHaveCount(0)
  await expect(daily.locator('[data-membership]')).toHaveCount(2)
  // The account has no membership: dimmed.
  await expect(daily.locator('[data-locked]')).toHaveCount(2)
  await expect(page.locator('header [data-updated]')).toHaveCount(1)
  await expect(page.getByRole('button', { name: '戰鬥紀錄' })).toHaveCount(0)
  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)
  await info.attach('missions', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })

  const hide = page.getByRole('switch', { name: '隱藏會員任務' })
  await hide.click()
  await expect(daily.locator('[data-mission]')).toHaveCount(8)
  await expect(weekly.locator('[data-mission]')).toHaveCount(11)
  await hide.click()
  await expect(daily.locator('[data-mission]')).toHaveCount(10)

  await page.getByRole('button', { name: '小號' }).click()
  await expect(daily.getByText('已重置')).toHaveCount(1)
  await expect(daily.locator('[data-rewarded]')).toHaveCount(0)
  await expect(weekly.getByText('已重置')).toHaveCount(0)

  // Back on a page about fights, the fight field is there again and the header has nothing of this page.
  await page.evaluate(() => (location.hash = '#/'))
  await expect(page.getByRole('button', { name: '戰鬥紀錄' })).toHaveCount(1)
  await expect(page.locator('header [data-updated]')).toHaveCount(0)
})

test('barter shops: the stock left this cycle, the weekly ones first', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/progress'))
  if (page.viewportSize()!.width < 640) await page.getByRole('tab', { name: /以物易物|Barter/ }).click()
  const card = page.locator('[data-kind=barter]')
  // Four are on sale (one ended), one bought to its limit this week, one bought last week (back in stock).
  await expect(card.locator('[data-barter]')).toHaveCount(4)
  await expect(card.locator('[data-rewarded]')).toHaveCount(1)
  await expect(card.locator('[data-reset]')).toHaveCount(1)
  await card.getByRole('button', { name: /每日|Daily/ }).click()
  await expect(card.locator('[data-barter]')).toHaveCount(2)
  // The one bought today is at its limit of 1.
  await expect(card.locator('[data-rewarded]')).toHaveCount(1)
  await page.getByRole('button', { name: '小號' }).click()
  await expect(card.getByText(/還沒有以物易物資料|No barter data/)).toHaveCount(1)
  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)
})
