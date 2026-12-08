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

  // The top: what the window takes (its width over 320 px, down to a step); the + beyond it is disabled.
  const w = page.viewportSize()!.width
  const top = [50, 60, 75, 90, 100, 110, 125, 150, 175, 200, 225, 250].filter((z) => z <= (w / 320) * 100).at(-1)!
  for (let i = 0; i < 11; i++) {
    await press('放大頁面')
    // The menu shuts when the zoom changes the layout under it.
    if (!(await group.isVisible())) await page.getByRole('button', { name: '選單' }).click()
    if (!(await group.getByRole('button', { name: '放大頁面' }).isEnabled())) break
  }
  await shows(`${top}%`)
  await expect(group.getByRole('button', { name: '放大頁面' })).toBeDisabled()
  expect(await size()).toBeCloseTo(top * 0.16)
  expect((await page.evaluate(measurePage)).over).toBeLessThanOrEqual(0)

  // Kept after a reload. The page's script runs after `load` returns, so the size is waited for (not read at once).
  await page.reload()
  await expect.poll(size).toBeCloseTo(top * 0.16)
  expect(await stored()).toBe(String(top))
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

test('a window that gets narrower lowers the zoom to what it takes, and back', async ({ page }) => {
  await open(page, { viewer: true })
  test.skip(page.viewportSize()!.width < 1000, 'the wide window only')
  const size = () => page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize))
  await page.evaluate(() => localStorage.setItem('mmk.zoom', '250'))
  await page.reload()
  await expect.poll(size).toBe(40)
  // 393 px takes 110% at most; what this device chose (250%) is kept for the wide window.
  await page.setViewportSize({ width: 393, height: 852 })
  await expect.poll(size).toBeCloseTo(17.6)
  expect(await page.evaluate(() => localStorage.getItem('mmk.zoom'))).toBe('250')
  await page.setViewportSize({ width: 1280, height: 800 })
  await expect.poll(size).toBe(40)
})
