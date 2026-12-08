// Page zoom in the side menu: "− 100% +" (stacked in the icons-only column), steps from 50% to 250%, kept on the
// device, and the page still fits at both ends.
import { expect, isPhone, measurePage, open, test } from './lib'

test('page zoom steps, resets, is kept, and the page still fits @smoke', async ({ page }) => {
  await open(page, { viewer: true })
  // A phone keeps the menu in a drawer.
  if (isPhone(page)) await page.getByRole('button', { name: '選單' }).click()
  const group = page.getByRole('group', { name: '頁面縮放' })
  const more = group.getByRole('button', { name: '放大頁面' })
  const less = group.getByRole('button', { name: '縮小頁面' })
  const pct = group.getByRole('button', { name: /^頁面縮放 / })
  const size = () => page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize))
  const stored = () => page.evaluate(() => localStorage.getItem('mmk.zoom'))

  await expect(pct).toHaveText('100%')
  expect(await size()).toBe(16)
  await more.click()
  await expect(pct).toHaveText('110%')
  expect(await size()).toBeCloseTo(17.6)
  expect(await stored()).toBe('110')
  await less.click()
  await less.click()
  await expect(pct).toHaveText('90%')
  await pct.click()
  await expect(pct).toHaveText('100%')

  // The ends: the button that cannot go further is disabled.
  for (let i = 0; i < 4; i++) await less.click()
  await expect(pct).toHaveText('50%')
  await expect(less).toBeDisabled()
  expect(await size()).toBe(8)
  expect((await page.evaluate(measurePage)).over).toBeLessThanOrEqual(0)

  for (let i = 0; i < 11; i++) await more.click()
  await expect(pct).toHaveText('250%')
  await expect(more).toBeDisabled()
  expect(await size()).toBe(40)
  expect((await page.evaluate(measurePage)).over).toBeLessThanOrEqual(0)

  // Kept after a reload, and applied before the app shows.
  await page.reload()
  expect(await size()).toBe(40)
  expect(await stored()).toBe('250')
})

test('Ctrl and + − 0 zoom the page', async ({ page }) => {
  await open(page, { viewer: true })
  const size = () => page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize))
  await page.keyboard.press('Control+=')
  await expect.poll(size).toBeCloseTo(17.6)
  await page.keyboard.press('Control+-')
  await page.keyboard.press('Control+-')
  await expect.poll(size).toBeCloseTo(14.4)
  await page.keyboard.press('Control+0')
  await expect.poll(size).toBe(16)
})
