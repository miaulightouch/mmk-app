// The shop stock page on made-up shops (src/dev/progress.ts): empty at first with the way in; the dialog lists the
// shops by area, folding, searchable; what is picked shows with what is left of it, by area or in the player's order,
// and is still there on opening the page again.
import { expect, open, test } from './lib'
import { L, pattern } from './text'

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
  await expect(picker.getByRole('button', { name: L('barter.selectAllOrNone') })).toHaveAttribute('data-state', 'some')
  await page.locator('[data-search]').fill('地區甲')
  await expect(picker.locator('[data-shop]')).toHaveCount(2)
  // The letters searched for are marked, on the price too.
  await page.locator('[data-search]').fill('糖')
  await expect(picker.locator('[data-product] mark')).toHaveCount(1)
  await page.locator('[data-search]').fill('米')
  await expect(picker.locator('[data-product] mark')).toHaveCount(2)
  await page.locator('[data-search]').fill('no-such-product')
  await expect(picker.locator('[data-shop]')).toHaveCount(0)
  await page.locator('[data-search]').fill('')
  // A whole shop at once.
  const all = picker.getByRole('button', { name: L('barter.selectAllOrNone') }).first()
  await expect(all).toHaveAttribute('data-state', 'none')
  await all.click()
  await expect(all).toHaveAttribute('data-state', 'all')
  await page.getByRole('button', { name: L('common.done') }).click()

  // The weekly shop's products on sale (one ended): 3 of 4; the daily one's one.
  const shops = page.locator('[data-shop]')
  await expect(shops).toHaveCount(2)
  await expect(page.locator('[data-barter]')).toHaveCount(4)
  // One is bought to its limit this week, one today.
  await expect(page.locator('[data-left]', { hasText: L('barter.soldOut') })).toHaveCount(2)
  await expect(page.locator('[data-group]')).toHaveCount(2)

  // What the products still to buy cost, against what is held: item 1 (needs 2 × 2, holds 1 + 1) lacks 2; item 2 (3, holds 3) is enough.
  await expect(page.locator('[data-lack]')).toHaveCount(1)
  await expect(page.locator('[data-lack]')).toContainText(L('barter.short', { n: 2 }))

  // Not by area: one list, and the order moved by the arrows.
  await page.getByRole('switch', { name: L('barter.layout') }).click()
  await expect(page.locator('[data-group]')).toHaveCount(1)
  const first = await shops.first().innerText()
  await page.locator('[data-arrange]').click()
  await shops
    .first()
    .getByRole('button', { name: pattern('common.moveDown') })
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

test('shop stock: the materials still to buy, taken apart into base ones', async ({ page }, info) => {
  await page.addInitScript(() =>
    localStorage.setItem('barter.tracked', JSON.stringify([1001, 1002, 1003, 1004, 2001, 2002])),
  )
  await open(page)
  await page.evaluate(() => (location.hash = '#/shops'))
  // The page keeps the two tabs only below 768px (BarterPage `wide`); wider, the materials are a column.
  if ((page.viewportSize()?.width ?? 0) < 768) {
    // The label gains its count once the stock has loaded; clicking before that is lost when the page settles.
    const needs = page.getByRole('tab', { name: new RegExp(`${L('barter.missingMaterials')} \\d+`) })
    await expect(needs).toBeVisible()
    await needs.click()
    await expect(needs).toHaveAttribute('aria-selected', 'true')
  }
  const lack = page.locator('[data-lack]')
  await expect(lack.first()).toBeVisible()
  const before = await lack.count()
  await info.attach('needs-before', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })
  await expect(page.locator('[data-need-craft]')).toHaveCount(0)

  // Taken apart: one flat list of what is short, the items to make among it tagged (short by what of them is not
  // held), and the base materials short; held ones are not made again.
  await page.getByRole('switch', { name: L('barter.breakDownIntoBase') }).click()
  await expect(page.locator('[data-lack] [data-need-craft]').first()).toBeVisible()
  await expect(page.locator('[data-lack="item:13"]')).toContainText('鐵礦石')
  await expect(page.locator('[data-lack="item:13"] [data-need-craft]')).toHaveCount(0)
  // Item 1 (needs 4, holds 2) is now to make: still short 2, and tagged.
  await expect(page.locator('[data-lack="item:1"]')).toContainText(L('barter.short', { n: 2 }))
  await expect(page.locator('[data-lack="item:1"] [data-need-craft]')).toHaveText(L('barter.craft'))
  // Item 4 is made two ways: the one with fewer base materials first, the other a click on its tag away.
  const made = page.locator('[data-lack="item:4"] [data-need-craft]')
  await expect(made).toContainText('1/2')
  await made.click()
  await expect(made).toContainText('2/2')
  // Every row is as tall as the others: the tag stays on the name's line.
  const heights = await lack.evaluateAll((rows) => rows.map((r) => Math.round(r.getBoundingClientRect().height)))
  expect(new Set(heights).size, `row heights ${heights}`).toBe(1)
  await info.attach('needs-after', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })
  // Off again: back to what the products cost.
  await page.getByRole('switch', { name: L('barter.breakDownIntoBase') }).click()
  await expect(lack).toHaveCount(before)
})
