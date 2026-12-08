// Page zoom in the side menu: "− 100% +" (stacked in the icons-only column), steps from 50% to 250%, kept on the
// device, and the page still fits at both ends.
import { expect, measurePage, open, test } from './lib'

test('page zoom steps, resets, is kept, and the page still fits @smoke', async ({ page }) => {
  await open(page, { viewer: true })
  const group = page.getByRole('group', { name: '頁面縮放' })
  const pct = group.getByRole('button', { name: /^頁面縮放 / })
  // A phone keeps the menu in a drawer, and so does any window the zoom has made as narrow: open it when it is shut.
  const press = async (name: '放大頁面' | '縮小頁面' | 'reset') => {
    if (!(await group.isVisible())) await page.getByRole('button', { name: '選單' }).click()
    await (name === 'reset' ? pct : group.getByRole('button', { name })).click()
  }
  const size = () => page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize))
  const stored = () => page.evaluate(() => localStorage.getItem('mmk.zoom'))
  const shows = async (text: string) => {
    if (!(await group.isVisible())) await page.getByRole('button', { name: '選單' }).click()
    await expect(pct).toHaveText(text)
  }

  await shows('100%')
  expect(await size()).toBe(16)
  await press('放大頁面')
  await shows('110%')
  expect(await size()).toBeCloseTo(17.6)
  expect(await stored()).toBe('110')
  await press('縮小頁面')
  await press('縮小頁面')
  await shows('90%')
  await press('reset')
  await shows('100%')

  // The ends: the button that cannot go further is disabled.
  for (let i = 0; i < 4; i++) await press('縮小頁面')
  await shows('50%')
  await expect(group.getByRole('button', { name: '縮小頁面' })).toBeDisabled()
  // WebKit keeps text from going below 9 px, the root's too: its 50% is a little more.
  expect(await size()).toBeGreaterThanOrEqual(8)
  expect(await size()).toBeLessThanOrEqual(9)
  expect((await page.evaluate(measurePage)).over).toBeLessThanOrEqual(0)

  for (let i = 0; i < 11; i++) await press('放大頁面')
  await shows('250%')
  await expect(group.getByRole('button', { name: '放大頁面' })).toBeDisabled()
  expect(await size()).toBe(40)
  expect((await page.evaluate(measurePage)).over).toBeLessThanOrEqual(0)

  // Kept after a reload. The page's script runs after `load` returns, so the size is waited for (not read at once).
  await page.reload()
  await expect.poll(size).toBe(40)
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

test('the layout follows the window over the zoom, not the window alone', async ({ page }) => {
  await open(page, { viewer: true })
  const w = page.viewportSize()!.width
  const bp = () => page.evaluate(() => document.documentElement.dataset.bp ?? '')
  const zoom = async (pct: number) => {
    await page.evaluate((p) => localStorage.setItem('mmk.zoom', String(p)), pct)
    await page.reload()
    await page.waitForFunction(() => !!document.querySelector('#app')?.children.length)
  }
  // 1280 px at 250% is 512 px: narrow (no column beside the page, a drawer instead); at 100% it is wide.
  test.skip(w < 1000, 'the wide window only')
  expect(await bp()).toContain('lg')
  await expect(page.locator('nav[aria-label="頁面"]')).toBeVisible()
  await zoom(250)
  expect(await bp()).toBe('')
  await expect(page.locator('nav[aria-label="頁面"]')).toHaveCount(0)
  await page.getByRole('button', { name: '選單' }).click()
  const group = page.getByRole('group', { name: '頁面縮放' })
  await expect(group).toBeVisible()
  await group.getByRole('button', { name: '縮小頁面' }).click()
  await expect(group.getByRole('button', { name: /^頁面縮放 / })).toHaveText('225%')
  // 150%: 853 px: the column is back (medium), and the zoom is still in reach at the foot.
  await page.keyboard.press('Escape')
  await zoom(150)
  expect(await bp()).toContain('sm')
  await expect(page.locator('nav[aria-label="頁面"]')).toBeVisible()
  await expect(page.getByRole('group', { name: '頁面縮放' })).toBeInViewport()
  await expect(page.getByRole('link', { name: '設定' })).toBeInViewport()
})
