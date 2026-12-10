// The bag and storage page on the made-up character (src/dev/character.ts, src/dev/progress.ts): a tab for the bag and
// each storage (with how full the one shown is), what each holds with its name under it, and the fourth tab, the
// materials still to buy. The page keeps its own height: the tabs stay at the top and the items scroll.
import type { Page } from '@playwright/test'
import { expect, expectLongNameWhole, open, test } from './lib'

/** A picture of one transparent pixel. */
const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII='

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
  let asked = 0
  await page.route('**/__e2e_icon/item/sample_missing.png', (route) => {
    asked++
    return route.fulfill({ contentType: 'image/png', body: 'not a picture' })
  })
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-load]')).toContainText('869.7')
  // What is in the bag, most first; then in the account's storage.
  await expect(page.locator('[data-item]')).toHaveCount(3)
  const missing = page.locator('[data-item][data-key="3"]')
  await expect(missing.locator('img')).toHaveCount(0)
  await expect(missing).toContainText('無圖')
  await expect(missing.locator('[data-dye-unknown]')).toHaveCount(0)
  // One with a picture shows only it (no name standing in); one drawn in grey for want of a dye is marked so.
  const plain = page.locator('[data-item][data-key="1"]')
  const grey = page.locator('[data-item][data-key="2"]')
  for (const x of [plain, grey]) {
    await expect(x.locator('img')).toHaveCount(1)
    // The picture's own box: no name over it.
    await expect(x.locator('img').locator('xpath=..')).not.toContainText('錠塊')
  }
  await expect(plain.locator('[data-dye-unknown]')).toHaveCount(0)
  await expect(grey.locator('[data-dye-unknown]')).toHaveCount(1)
  await expect(page.locator('[data-item]').first()).toHaveAttribute('data-key', '2')
  await expect(page.locator('[data-item]').first()).toHaveAttribute('title', '錠塊乙 ×3')
  await expect(page.locator('[data-item]').first().locator('[data-item-name]')).toHaveText('錠塊乙')
  await page.locator('[data-place=accountStorage]').click()
  await expect(page.locator('[data-item]')).toHaveCount(1)
  // A picture that did not load is not asked for again (the app keeps it as failed), on coming back to the page either.
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]').first()).toBeVisible()
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(missing).toContainText('無圖')
  expect(asked).toBe(1)
  await page.locator('[data-place=accountStorage]').click()
  // Storage weight not told yet: capacity only.
  await page.locator('[data-place=characterStorage]').click()
  await expect(page.locator('[data-load-text]')).toHaveAttribute('data-load-weight', 'unknown')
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
      x: null,
      y: null,
      zone: 100001,
      bag: null,
      accountStorage: null,
      characterStorage: null,
      equipment: [],
      equipmentKnown: false,
    })
  })
  await expect(page.locator('[data-load]')).toHaveCount(0)
})

test('items: a picture that did not load is asked for again later, and shown', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 })
  await page.clock.install()
  await page.clock.resume()
  await open(page)
  // Not a picture the first time (the server busy, the network dropped), the client's picture after.
  let asked = 0
  await page.route('**/__e2e_icon/item/sample_missing.png', (route) => {
    asked++
    return asked === 1
      ? route.fulfill({ contentType: 'image/png', body: 'not a picture' })
      : route.fulfill({ contentType: 'image/png', body: Buffer.from(PNG, 'base64') })
  })
  // The clock stands still from here: the wait starts at the failure and moves only by the fast-forwards below, not by
  // the real time the test spends waiting on the page.
  await page.clock.pauseAt(await page.evaluate(() => Date.now() + 1000))
  await page.evaluate(() => (location.hash = '#/items'))
  const missing = page.locator('[data-item][data-key="3"]')
  await expect(missing).toContainText('無圖')
  await expect(missing.locator('img')).toHaveCount(0)
  expect(asked).toBe(1)
  // Not just before the first wait (the names store's ICON_RETRY_MS, 30 s) is over, then again by itself once it is.
  await page.clock.fastForward(29_000)
  await expect(missing.locator('img')).toHaveCount(0)
  expect(asked).toBe(1)
  await page.clock.fastForward(1_000)
  await expect(missing.locator('img')).toHaveCount(1)
  expect(asked).toBe(2)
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

test('items: a tile is coloured by the item’s rarity, neutral where it is not told', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-item]').first()).toBeVisible()
  // Fixture: item 2 epic, item 1 rare, item 3 not told.
  await expect(page.locator('[data-item][data-key="2"] [data-tile]')).toHaveAttribute('data-rarity', 'epic')
  await expect(page.locator('[data-item][data-key="3"] [data-tile]')).toHaveAttribute('data-rarity', 'unknown')
  const border = (key: number) =>
    page.locator(`[data-item][data-key="${key}"] [data-tile]`).evaluate((e) => getComputedStyle(e).borderTopColor)
  const [epic, rare, none] = [await border(2), await border(1), await border(3)]
  expect(new Set([epic, rare, none]).size, 'each rarity has its own colour').toBe(3)
  // Not black: the picture shows on it.
  const bg = await page
    .locator('[data-item][data-key="3"] [data-tile]')
    .evaluate((e) => getComputedStyle(e).backgroundImage)
  expect(bg).toContain('gradient')
})
