// The bag and storage page on the made-up character (src/dev/character.ts, src/dev/progress.ts): a tab for the bag and
// each storage (with how full the one shown is), what each holds with its name under it, and the fourth tab, the
// materials still to buy. The page keeps its own height: the tabs stay at the top and the items scroll.
import type { Page } from '@playwright/test'
import { expect, expectLongNameWhole, open, test } from './lib'

/** Where the tabs and the items stand. */
const box = (page: Page, selector: string) =>
  page.evaluate((s) => {
    const r = document.querySelector(s)!.getBoundingClientRect()
    return { top: r.top, bottom: r.bottom, height: r.height }
  }, selector)

test('items: how full a place is, what is held', async ({ page }, info) => {
  await page.setViewportSize({ width: 1280, height: 900 })
  await open(page)
  // The client's picture of item 3 does not load (a 404 would log a console error): its name stands in, not a broken image.
  await page.route('**/__e2e_icon/item/sample_missing.png', (route) =>
    route.fulfill({ contentType: 'image/png', body: 'not a picture' }),
  )
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-load]')).toContainText('869.7')
  // What is in the bag, most first; then in the account's storage.
  await expect(page.locator('[data-item]')).toHaveCount(3)
  const missing = page.locator('[data-item][data-key="3"]')
  await expect(missing.locator('img')).toHaveCount(0)
  await expect(missing).toContainText('無圖')
  await expect(page.locator('[data-item]').first()).toHaveAttribute('data-key', '2')
  await expect(page.locator('[data-item]').first()).toHaveAttribute('title', '錠塊乙 ×3')
  await expect(page.locator('[data-item]').first().locator('[data-item-name]')).toHaveText('錠塊乙')
  await page.locator('[data-place=accountStorage]').click()
  await expect(page.locator('[data-item]')).toHaveCount(1)
  // Storage weight not told yet: capacity only.
  await page.locator('[data-place=characterStorage]').click()
  await expect(page.locator('[data-load]')).toContainText('?')
  await expect(page.locator('[data-items-empty]')).toBeVisible()
  // No title on the card, and no wallet here: it is on the character page.
  await expect(page.locator('[data-items] .card-title')).toHaveCount(0)
  await expect(page.locator('[data-currencies]')).toHaveCount(0)
  await page.locator('[data-place=bag]').click()
  await info.attach('items', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })

  // The app tells of a change: no weights told, none shown.
  await page.evaluate(() => {
    const w = window as unknown as { __fixtureEmit: (n: string, p: unknown) => void }
    w.__fixtureEmit('character', {
      name: '角色甲',
      job: 100005,
      level: 86,
      combatScore: 43000,
      zone: 100001,
      activity: 'combat',
      bag: null,
      accountStorage: null,
      characterStorage: null,
      equipment: [],
      equipmentKnown: false,
    })
  })
  await expect(page.locator('[data-load]')).toHaveCount(0)
})

test('items: on a phone how full a place is stands in its tab, not in a row of its own', async ({ page }, info) => {
  await page.setViewportSize({ width: 393, height: 852 })
  await open(page)
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-place=bag] [data-tab-load]')).toContainText('869.7/')
  await expect(page.locator('[data-load]')).toBeHidden()
  // Only the tab shown carries it, and the row of tabs stays within the page.
  await expect(page.locator('[data-tab-load]')).toHaveCount(1)
  expect(
    await page.locator('[data-places]').evaluate((e) => e.scrollWidth - e.clientWidth),
    'tabs wider than page',
  ).toBe(0)
  await page.locator('[data-place=accountStorage]').click()
  await expect(page.locator('[data-place=accountStorage] [data-tab-load]')).toBeVisible()
  await info.attach('items-phone', { body: await page.screenshot(), contentType: 'image/png' })
})

test('items: the tabs are the other pages’ tab row: the bag and the two storages', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-places] [role=tab]')).toHaveCount(3)
  await expect(page.locator('[data-places]')).toHaveClass(/\btab-bar\b/)
  await expect(page.locator('[data-places] [role=tab]').first()).toHaveClass(/\btab-item\b/)
  await expect(page.locator('[data-place=needs]')).toHaveCount(0)
})

for (const [width, height] of [
  [1280, 560],
  [393, 560],
] as const) {
  test(`items: at ${width} the page keeps its height, the tabs stay and the items scroll`, async ({ page }) => {
    await page.setViewportSize({ width, height })
    await open(page)
    // More items than fit: the bag again and again (the scroll is what is measured, not the items).
    await page.evaluate(() => (location.hash = '#/items'))
    await expect(page.locator('[data-item]').first()).toBeVisible()
    await page.evaluate(() => {
      const ul = document.querySelector('[data-item-grid]')!
      const li = ul.querySelector('li')!
      for (let i = 0; i < 80; i++) ul.appendChild(li.cloneNode(true))
    })
    const before = await box(page, '[data-places]')
    const { main, card, scroll, wide, tall } = await page.evaluate(() => {
      const m = document.querySelector('main')!
      const s = document.querySelector('[data-item-scroll]')!
      return {
        main: m.getBoundingClientRect(),
        card: document.querySelector('[data-items]')!.getBoundingClientRect(),
        scroll: getComputedStyle(s).overflowY,
        wide: m.scrollWidth - m.clientWidth,
        tall: s.scrollHeight - s.clientHeight,
      }
    })
    expect(scroll).toBe('auto')
    expect(tall, 'more than fits: the items scroll').toBeGreaterThan(0)
    expect(wide, 'wider than the page').toBe(0)
    expect(main.bottom - card.bottom, 'the card reaches the page bottom (its padding)').toBeLessThan(16)
    await page.locator('[data-item-scroll]').evaluate((e) => (e.scrollTop = 400))
    const after = await box(page, '[data-places]')
    expect(after.top, 'the tabs have not moved').toBe(before.top)
  })
}
test('items: a viewer sees it as well', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-item]').first()).toBeVisible()
})

test('items: an item name too long for its place is shown whole, in more lines', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-item]').first()).toBeVisible()
  for (const [width, height] of [
    [393, 852],
    [1280, 800],
  ] as const) {
    await page.setViewportSize({ width, height })
    await expectLongNameWhole(page, '[data-item-name]', `items ${width}`)
  }
})

test('items: the materials still to buy, taken apart into base ones', async ({ page }, info) => {
  await page.addInitScript(() =>
    localStorage.setItem('barter.tracked', JSON.stringify([1001, 1002, 1003, 1004, 2001, 2002])),
  )
  await open(page)
  await page.evaluate(() => (location.hash = '#/items'))
  await page.locator('[data-place=needs]').click()
  const lack = page.locator('[data-lack]')
  await expect(lack.first()).toBeVisible()
  const before = await lack.count()
  await info.attach('needs-before', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })
  await expect(page.locator('[data-needs-made]')).toHaveCount(0)

  // Taken apart: only base materials are left, and what is to be made is listed (the held ones are not made again).
  await page.getByRole('switch', { name: '拆成基礎材料' }).click()
  await expect(page.locator('[data-needs-made]')).toBeVisible()
  await expect(page.locator('[data-lack][data-lack="item:13"]')).toContainText('鐵礦石')
  await expect(page.locator('[data-lack][data-lack="item:1"]')).toHaveCount(0)
  // Item 4 is made two ways: the one with fewer base materials first, the other a click away.
  const made = page.locator('[data-needs-made] li', { hasText: '米' })
  await expect(made.locator('button')).toContainText('1/2')
  await made.locator('button').click()
  await expect(made.locator('button')).toContainText('2/2')
  await info.attach('needs-after', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })
  // Off again: back to what the products cost.
  await page.getByRole('switch', { name: '拆成基礎材料' }).click()
  await expect(lack).toHaveCount(before)
})
