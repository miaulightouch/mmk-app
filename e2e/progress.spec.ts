// The daily and weekly missions page on made-up missions (src/dev/progress.ts): both lists whole, nothing wider than
// the page, and a character last played before the reset shown as started over; missions needing a membership marked,
// dimmed while the account has none, and left out on asking (a switch, shown while the account lacks one); when it was heard in the top bar, and no fight field or replay bar (not a page about fights).
import { expect, open, test } from './lib'
import { L } from './text'

test('daily and weekly missions', async ({ page }, info) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/progress'))
  const daily = page.locator('[data-kind=daily]')
  const weekly = page.locator('[data-kind=weekly]')
  await expect(daily.locator('[data-mission]')).toHaveCount(10)
  await expect(weekly.locator('[data-mission]')).toHaveCount(12)
  // Rewards taken: dimmed, their counts kept.
  await expect(daily.locator('[data-rewarded]')).toHaveCount(4)
  await expect(daily.getByText(L('progress.resetPending'))).toHaveCount(0)
  await expect(daily.locator('[data-membership]')).toHaveCount(2)
  // The account has no membership: dimmed.
  await expect(daily.locator('[data-locked]')).toHaveCount(2)
  await expect(page.locator('header [data-updated]')).toHaveCount(1)
  await expect(page.getByRole('button', { name: L('common.fightHistory') })).toHaveCount(0)
  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)
  await info.attach('missions', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })

  const hide = page.getByRole('switch', { name: L('settings.progress.hideMembership') })
  await hide.click()
  await expect(daily.locator('[data-mission]')).toHaveCount(8)
  await expect(weekly.locator('[data-mission]')).toHaveCount(11)
  await hide.click()
  await expect(daily.locator('[data-mission]')).toHaveCount(10)

  await page.getByRole('button', { name: '小號' }).click()
  await expect(daily.getByText(L('progress.resetPending'))).toHaveCount(1)
  await expect(daily.locator('[data-rewarded]')).toHaveCount(0)
  await expect(weekly.getByText(L('progress.resetPending'))).toHaveCount(0)

  // Back on a page about fights, the fight field is there again and the header has nothing of this page.
  await page.evaluate(() => (location.hash = '#/'))
  await expect(page.getByRole('button', { name: L('common.fightHistory') })).toHaveCount(1)
  await expect(page.locator('header [data-updated]')).toHaveCount(0)
})

test('two characters of one name are picked by their keys', async ({ page }) => {
  await open(page, { sameName: true })
  await page.evaluate(() => (location.hash = '#/progress'))
  const daily = page.locator('[data-kind=daily]')
  const buttons = page.locator('[data-character-picker] [data-character]')
  await expect(buttons).toHaveCount(2)
  await expect(buttons.nth(0)).toHaveAttribute('aria-pressed', 'true')
  await expect(daily.getByText(L('progress.resetPending'))).toHaveCount(0)
  // The second, though of the same name, is its own: last played before the reset.
  await buttons.nth(1).click()
  await expect(buttons.nth(1)).toHaveAttribute('aria-pressed', 'true')
  await expect(buttons.nth(0)).toHaveAttribute('aria-pressed', 'false')
  await expect(daily.getByText(L('progress.resetPending'))).toHaveCount(1)
})

test('records: a tile whose picture does not load is laid out as one without', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/progress'))
  const holes = page.locator('[data-black-hole]')
  await expect(holes).toHaveCount(2)
  // The picture inside the ring, and the count on a line of its own under the name.
  await expect(holes.first().locator('img')).toHaveCount(1)
  await expect(holes.first().locator('svg ~ [data-count]')).toHaveCount(0)
  // Not a picture (asked for after the page opens, so this answer comes before the usual one): no broken image, the
  // count back inside the ring.
  await open(page)
  await page.route('**/__e2e_icon/field/sample_hole.png', (route) =>
    route.fulfill({ contentType: 'image/png', body: 'not a picture' }),
  )
  await page.evaluate(() => (location.hash = '#/progress'))
  await expect(holes).toHaveCount(2)
  await expect(holes.first().locator('img')).toHaveCount(0)
  await expect(holes.first().locator('[data-count]')).toHaveCount(1)
  // Where the tiles are rings (not the one-line form some sizes switch to), the count is inside the ring.
  if (await holes.first().locator('svg').count()) {
    await expect(holes.first().locator('svg ~ [data-count]')).toHaveCount(1)
  }
})
