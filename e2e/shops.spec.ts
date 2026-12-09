// The shop stock page on made-up shops (src/dev/progress.ts): empty at first with the way in; the dialog lists the
// shops by area, folding, searchable; what is picked shows with what is left of it, by area or in the player's order,
// and is still there on opening the page again.
import { expect, open, test } from './lib'

test('shop stock: pick what to follow, then see what is left', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/shops'))
  await expect(page.locator('[data-empty]')).toHaveCount(1)
  await page.locator('[data-add]').click()

  // By area; the shops of an area fold, as do the products of a shop.
  const picker = page.locator('[data-picker]')
  await expect(picker.locator('[data-region]')).toHaveCount(2)
  await expect(picker.locator('[data-shop]')).toHaveCount(3)
  await expect(picker.locator('[data-product]')).toHaveCount(0)
  await picker.locator('[data-shop] button[aria-expanded]').first().click()
  await expect(picker.locator('[data-product]')).toHaveCount(3)

  // Search names an item, a shop, a merchant or an area.
  await page.locator('[data-search]').fill('麵粉')
  await expect(picker.locator('[data-shop]')).toHaveCount(1)
  await picker.locator('[data-product]').click()
  // One of the shop's two products is followed, though all that shows is: the shop is not whole.
  await expect(picker.getByRole('button', { name: '全選／全不選' })).toHaveAttribute('data-state', 'some')
  await page.locator('[data-search]').fill('地區甲')
  await expect(picker.locator('[data-shop]')).toHaveCount(2)
  // The letters searched for are marked, on the price too.
  await page.locator('[data-search]').fill('糖')
  await expect(picker.locator('[data-product] mark')).toHaveCount(1)
  await page.locator('[data-search]').fill('米')
  await expect(picker.locator('[data-product] mark')).toHaveCount(2)
  await page.locator('[data-search]').fill('沒有這個')
  await expect(picker.locator('[data-shop]')).toHaveCount(0)
  await page.locator('[data-search]').fill('')
  // A whole shop at once.
  const all = picker.getByRole('button', { name: '全選／全不選' }).first()
  await expect(all).toHaveAttribute('data-state', 'none')
  await all.click()
  await expect(all).toHaveAttribute('data-state', 'all')
  await page.getByRole('button', { name: '完成' }).click()

  // The weekly shop's products on sale (one ended): 3 of 4; the daily one's one.
  const shops = page.locator('[data-shop]')
  await expect(shops).toHaveCount(2)
  await expect(page.locator('[data-barter]')).toHaveCount(4)
  // One is bought to its limit this week, one today.
  await expect(page.locator('[data-left]', { hasText: '已買完' })).toHaveCount(2)
  await expect(page.locator('[data-group]')).toHaveCount(2)

  // What the products still to buy cost, against what is held: item 1 (needs 2 × 2, holds 1 + 1) lacks 2; item 2 (3, holds 3) is enough.
  await expect(page.locator('[data-lack]')).toHaveCount(1)
  await expect(page.locator('[data-lack]')).toContainText(/缺 2|Short 2/)

  // Not by area: one list, and the order moved by the arrows.
  await page.getByRole('switch', { name: '排列方式' }).click()
  await expect(page.locator('[data-group]')).toHaveCount(1)
  const first = await shops.first().innerText()
  await page.locator('[data-arrange]').click()
  await shops
    .first()
    .getByRole('button', { name: /往下|down/ })
    .click()
  expect(await shops.first().innerText()).not.toBe(first)

  // Kept for the next visit.
  await page.reload()
  await page.evaluate(() => (location.hash = '#/shops'))
  await expect(page.locator('[data-barter]')).toHaveCount(4)

  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)
})
