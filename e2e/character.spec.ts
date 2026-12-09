// The character page on a made-up character (src/dev/character.ts): its gear in two columns with how far each piece
// is enhanced, who it is in between, what it is doing (and the quest it is on) and where, and what it carries (the moneys
// shown chosen on the page or the settings page). On a
// phone it is one column, nothing wider than the page. A change told by the app shows at once.
import { expect, open, test } from './lib'

test('character: gear, who and where, what it carries', async ({ page }, info) => {
  await open(page)
  // The client's picture of item 3 does not load (a 404 would log a console error): its name stands in, not a broken image.
  await page.route('**/__e2e_icon/item/sample_missing.png', (route) =>
    route.fulfill({ contentType: 'image/png', body: 'not a picture' }),
  )
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]')).toHaveCount(10)
  await expect(page.locator('[data-column=left] [data-slot]').first()).toHaveAttribute('data-name', 'weapon')
  await expect(page.locator('[data-slot][data-name=weapon] [data-enhance]')).toHaveText('+9')
  // Gear icons; a dyed piece's as dyed.
  await expect(page.locator('[data-slot][data-name=weapon] [data-gear-icon]')).toHaveAttribute(
    'src',
    /item\/sample_weapon\.png/,
  )
  await expect(page.locator('[data-slot][data-name=head] [data-gear-icon]')).toHaveAttribute(
    'src',
    /item\/sample_helmet\.dyeff0000ff0{40}\.png/,
  )
  // Enhanced to +0: no badge.
  await expect(page.locator('[data-slot][data-name=emblem] [data-enhance]')).toHaveCount(0)
  await expect(page.locator('[data-name]').filter({ hasText: '角色甲' })).toHaveCount(1)
  await expect(page.locator('[data-level]')).toHaveText('Lv.85')
  await expect(page.locator('[data-job]')).toHaveText('職業 001')
  await expect(page.locator('[data-combat-score]')).toContainText((42367).toLocaleString('en-US'))
  await expect(page.locator('[data-activity]')).toHaveAttribute('data-value', 'gathering')
  await expect(page.locator('[data-zone]')).toHaveText('地區甲 002')
  await expect(page.locator('[data-load=bag]')).toContainText('869.7')
  // Storage weight not told yet: capacity only.
  await expect(page.locator('[data-load=character]')).toContainText('?')
  // The quest it is on: the first accepted one still to be done, the main story first (src/dev/progress.ts).
  await expect(page.locator('[data-quest]')).toContainText('第一步：收集素材 3/5')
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
  await page.getByRole('tab', { name: '顯示' }).click()
  const setting = page.locator('[data-money-choice="99"]').getByRole('switch')
  await expect(setting).toHaveAttribute('aria-checked', 'false')
  await setting.click()
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-money][data-key="99"]')).toBeVisible()
  await info.attach('character', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })

  // The app tells of a change: shown as it comes.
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
  await expect(page.locator('[data-level]')).toHaveText('Lv.86')
  await expect(page.locator('[data-activity]')).toHaveAttribute('data-value', 'combat')
  await expect(page.locator('[data-gear-unknown]')).toBeVisible()
  await expect(page.locator('[data-loads]')).toHaveCount(0)
})

test('character: one column on a phone', async ({ page }, info) => {
  await page.setViewportSize({ width: 393, height: 852 })
  await open(page)
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]')).toHaveCount(10)
  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)
  // Who it is comes first.
  const profile = await page.locator('[data-profile]').boundingBox()
  const gear = await page.locator('[data-column=left]').boundingBox()
  expect(profile!.y).toBeLessThan(gear!.y)
  await info.attach('character-phone', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })
})

test('character: a viewer sees it as well', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]')).toHaveCount(10)
})
