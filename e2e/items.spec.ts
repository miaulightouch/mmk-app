// The items page on the made-up character (src/dev/character.ts, src/dev/progress.ts): the three weights side by side
// (bars, or rings where the window is tall), the bag and the storages with each item's name under it, the wallet and
// the choice of moneys shown (from the page or the settings page), and the fourth tab, the materials still to buy.
// A wide window gives the page its whole height and the items scroll by themselves; a phone scrolls the page.
import type { Page } from '@playwright/test'
import { expect, expectLongNameWhole, open, test } from './lib'

/** How many lines the weights stand on (their tops, rounded). */
const rowsOf = (page: Page, kind: 'bars' | 'rings') =>
  page
    .locator(`[data-${kind}] [data-load]`)
    .evaluateAll((els) => new Set(els.map((e) => Math.round(e.getBoundingClientRect().top))).size)

test('items: weights, what is held, the wallet', async ({ page }, info) => {
  await page.setViewportSize({ width: 1280, height: 900 })
  await open(page)
  // The client's picture of item 3 does not load (a 404 would log a console error): its name stands in, not a broken image.
  await page.route('**/__e2e_icon/item/sample_missing.png', (route) =>
    route.fulfill({ contentType: 'image/png', body: 'not a picture' }),
  )
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-load=bag]')).toContainText('869.7')
  // Storage weight not told yet: capacity only.
  await expect(page.locator('[data-load=character]')).toContainText('?')
  // What is in the bag, most first; then in the account's storage.
  await expect(page.locator('[data-item]')).toHaveCount(3)
  const missing = page.locator('[data-item][data-key="3"]')
  await expect(missing.locator('img')).toHaveCount(0)
  await expect(missing).toContainText('無圖')
  await expect(page.locator('[data-item]').first()).toHaveAttribute('data-key', '2')
  await expect(page.locator('[data-item]').first()).toHaveAttribute('title', '錠塊乙 ×3')
  await page.locator('[data-place=accountStorage]').click()
  await expect(page.locator('[data-item]')).toHaveCount(1)
  await page.locator('[data-place=characterStorage]').click()
  await expect(page.locator('[data-items-empty]')).toBeVisible()
  await page.locator('[data-place=bag]').click()
  await expect(page.locator('[data-money][data-key="99"]')).toContainText((12345).toLocaleString('en-US'))
  // Each item's name under it.
  await expect(page.locator('[data-item]').first().locator('[data-item-name]')).toHaveText('錠塊乙')
  // The currency row opens the choice of moneys shown: hidden at once, and back.
  await page.locator('[data-currencies]').click()
  const choice = page.getByRole('dialog').locator('[data-money-choice="99"]')
  await expect(choice).toContainText('代幣甲')
  await choice.getByRole('switch').click()
  await page.locator('[data-money-choices-close]').click()
  await expect(page.locator('[data-money]')).toHaveCount(0)
  // The settings page holds the same choice.
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: '道具' }).click()
  const setting = page.locator('[data-money-choice="99"]').getByRole('switch')
  await expect(setting).toHaveAttribute('aria-checked', 'false')
  await setting.click()
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-money][data-key="99"]')).toBeVisible()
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
  await expect(page.locator('[data-loads]')).toHaveCount(0)
})

test('items: bars side by side in a low window, rings in a tall one', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 640 })
  await open(page)
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-bars] [data-load]')).toHaveCount(3)
  await expect.poll(() => rowsOf(page, 'bars'), { message: 'in one row' }).toBe(1)
  await page.setViewportSize({ width: 1280, height: 900 })
  await expect(page.locator('[data-rings] [data-load]')).toHaveCount(3)
  await expect(page.locator('[data-bars]')).toHaveCount(0)
  await expect.poll(() => rowsOf(page, 'rings'), { message: 'in one row' }).toBe(1)
})

test('items: the fourth tab is the materials still to buy', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-places] [role=tab]')).toHaveCount(4)
  await page.locator('[data-place=needs]').click()
  await expect(page.locator('[data-needs]')).toBeVisible()
  await expect(page.locator('[data-item-grid]')).toHaveCount(0)
})

test('items: a wide window gives the page its height and the items scroll', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 })
  await open(page)
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-item]').first()).toBeVisible()
  const { main, card, scroll } = await page.evaluate(() => {
    const r = (s: string) => document.querySelector(s)!.getBoundingClientRect()
    return {
      main: r('main'),
      card: r('[data-items]'),
      scroll: getComputedStyle(document.querySelector('[data-item-scroll]')!).overflowY,
    }
  })
  expect(main.bottom - card.bottom, 'the card reaches the page bottom (its padding)').toBeLessThan(16)
  expect(scroll).toBe('auto')
})

test('items: a phone scrolls the whole page, nothing wider than it', async ({ page }, info) => {
  await page.setViewportSize({ width: 393, height: 852 })
  await open(page)
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-item]').first()).toBeVisible()
  const { wide, scroll, card, main } = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return {
      wide: m.scrollWidth - m.clientWidth,
      scroll: getComputedStyle(document.querySelector('[data-item-scroll]')!).overflowY,
      card: document.querySelector('[data-items]')!.getBoundingClientRect().height,
      main: m.clientHeight,
    }
  })
  expect(wide, 'wider than the page').toBe(0)
  expect(scroll, 'the items do not scroll by themselves').toBe('visible')
  expect(card, 'at least as tall as the page').toBeGreaterThan(0)
  expect(main).toBeGreaterThan(0)
  await info.attach('items-phone', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })
})

test('items: a viewer sees it as well', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/items'))
  await expect(page.locator('[data-item]').first()).toBeVisible()
})

test('items: an item or money name too long for its place is shown whole, in more lines', async ({ page }) => {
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
  // A money's name in the choice of moneys shown.
  await page.locator('[data-currencies]').click()
  await expectLongNameWhole(page, '[data-money-choice] span:not([role])', 'money choice')
})
