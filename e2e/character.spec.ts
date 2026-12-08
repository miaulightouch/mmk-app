// The character page on a made-up character (src/dev/character.ts): its gear in two columns with how far each piece
// is enhanced, who it is in between, what it is doing and where, and how much it carries; the item panel a shell. On a
// phone it is one column, nothing wider than the page. A change told by the app shows at once.
import { expect, open, test } from './lib'

test('character: gear, who and where, what it carries', async ({ page }, info) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]')).toHaveCount(10)
  await expect(page.locator('[data-column=left] [data-slot]').first()).toHaveAttribute('data-name', 'weapon')
  await expect(page.locator('[data-slot][data-name=weapon] [data-enhance]')).toHaveText('+9')
  // Enhanced to +0: no badge.
  await expect(page.locator('[data-slot][data-name=emblem] [data-enhance]')).toHaveCount(0)
  await expect(page.locator('[data-name]').filter({ hasText: '樣本角色' })).toHaveCount(1)
  await expect(page.locator('[data-level]')).toHaveText('Lv.85')
  await expect(page.locator('[data-job]')).toHaveText('職業 001')
  await expect(page.locator('[data-combat-score]')).toContainText((42367).toLocaleString('en-US'))
  await expect(page.locator('[data-activity]')).toHaveAttribute('data-value', 'gathering')
  await expect(page.locator('[data-zone]')).toHaveText('地區甲 002')
  await expect(page.locator('[data-load=bag]')).toContainText('869.7')
  // Storage weight not told yet: capacity only.
  await expect(page.locator('[data-load=character]')).toContainText('?')
  await expect(page.locator('[data-currencies]')).toBeVisible()
  await info.attach('character', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })

  // The app tells of a change: shown as it comes.
  await page.evaluate(() => {
    const w = window as unknown as { __fixtureEmit: (n: string, p: unknown) => void }
    w.__fixtureEmit('character', {
      name: '樣本角色',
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
