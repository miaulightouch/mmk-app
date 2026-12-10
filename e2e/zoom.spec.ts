// Page zoom in the side menu: "− 100% +" (a magnifier with a slider in the icons-only column), steps from 50% to 250%, kept on the
// device, and the page still fits at both ends.
import { expect, measurePage, open, test } from './lib'
import { L, pattern } from './text'

test('page zoom steps, resets, is kept, and the page still fits @smoke', async ({ page }) => {
  await open(page, { viewer: true })
  const group = page.getByRole('group', { name: L('zoom.label') })
  const magnifier = page.getByRole('button', { name: L('zoom.label'), exact: true })
  const slider = page.getByRole('slider', { name: L('zoom.label') })
  const zoomNow = () => page.evaluate(() => Number(document.documentElement.dataset.zoom))
  const size = () => page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize))
  const stored = () => page.evaluate(() => localStorage.getItem('mmk.zoom'))

  // The control in reach: the row (the full menu, and the drawer of a phone or of a window the zoom has made as
  // narrow: open it when it is shut), or the magnifier of the icons-only column, which opens the slider.
  const reach = async () => {
    if (await group.isVisible()) return 'row'
    if (await magnifier.isVisible()) {
      if (!(await slider.isVisible())) await magnifier.click()
      await expect(slider).toBeVisible()
      return 'slider'
    }
    await page.getByRole('button', { name: L('nav.menu') }).click()
    await expect(group).toBeVisible()
    return 'row'
  }
  const step = async (more: boolean) => {
    const was = await zoomNow()
    if ((await reach()) === 'row') await group.getByRole('button', { name: more ? L('zoom.in') : L('zoom.out') }).click()
    else {
      await slider.focus()
      await page.keyboard.press(more ? 'ArrowRight' : 'ArrowLeft')
    }
    await expect.poll(zoomNow).not.toBe(was)
  }
  const reset = async () => {
    if ((await reach()) === 'row') await group.getByRole('button', { name: pattern('zoom.title') }).click()
    else await page.getByRole('button', { name: L('zoom.reset') }).click()
    await expect.poll(zoomNow).toBe(100)
  }

  expect(await zoomNow()).toBe(100)
  expect(await size()).toBe(16)
  await step(true)
  expect(await zoomNow()).toBe(110)
  expect(await size()).toBeCloseTo(17.6)
  expect(await stored()).toBe('110')
  await step(false)
  await step(false)
  expect(await zoomNow()).toBe(90)
  await reset()

  // The bottom: 50%.
  for (let i = 0; i < 4; i++) await step(false)
  expect(await zoomNow()).toBe(50)
  // WebKit keeps text from going below 9 px, the root's too: its 50% is a little more.
  expect(await size()).toBeGreaterThanOrEqual(8)
  expect(await size()).toBeLessThanOrEqual(9)
  expect((await page.evaluate(measurePage)).over).toBeLessThanOrEqual(0)

  // The top: what the window takes (its width over 320 px, down to a step); nothing goes beyond it.
  const w = page.viewportSize()!.width
  const STEPS = [50, 60, 75, 90, 100, 110, 125, 150, 175, 200, 225, 250]
  const top = STEPS.filter((z) => z <= (w / 320) * 100).at(-1)!
  for (let i = 0; i < 11 && (await zoomNow()) < top; i++) await step(true)
  expect(await zoomNow()).toBe(top)
  if ((await reach()) === 'row') await expect(group.getByRole('button', { name: L('zoom.in') })).toBeDisabled()
  else {
    // The slider ends at the window's top, and rests there.
    await expect(slider).toHaveAttribute('max', String(STEPS.indexOf(top)))
    await expect(slider).toHaveValue(String(STEPS.indexOf(top)))
  }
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
  await expect(page.getByRole('navigation', { name: L('nav.pages') })).toBeVisible()
  await zoom(250)
  expect(await bp()).toBe('')
  await expect(page.getByRole('navigation', { name: L('nav.pages') })).toHaveCount(0)
  await page.getByRole('button', { name: L('nav.menu') }).click()
  const group = page.getByRole('group', { name: L('zoom.label') })
  await expect(group).toBeVisible()
  await group.getByRole('button', { name: L('zoom.out') }).click()
  await expect(group.getByRole('button', { name: pattern('zoom.title') })).toHaveText('225%')
  // 150%: 853 px: the column is back (medium), and the zoom is still in reach at the foot.
  await page.keyboard.press('Escape')
  await zoom(150)
  expect(await bp()).toContain('sm')
  expect(await bp()).toContain('md')
  await expect(page.getByRole('navigation', { name: L('nav.pages') })).toBeVisible()
  await expect(page.getByRole('button', { name: L('zoom.label'), exact: true })).toBeInViewport()
  await expect(page.getByRole('link', { name: L('nav.settings') })).toBeInViewport()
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

test('the character page takes its one column at the window over the zoom', async ({ page }) => {
  await open(page)
  test.skip(page.viewportSize()!.width < 1000, 'the wide window only')
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]')).toHaveCount(10)
  const profileFirst = async () => {
    const profile = (await page.locator('[data-profile]').boundingBox())!
    const gear = (await page.locator('[data-column=left]').boundingBox())!
    return profile.y < gear.y
  }
  // Three columns at 100%: the gear on both sides of who it is. At 250% (512 px) one column, who it is first.
  expect(await profileFirst()).toBe(false)
  await page.evaluate(() => localStorage.setItem('mmk.zoom', '250'))
  await page.reload()
  await page.locator('[data-slot]').first().waitFor()
  await expect.poll(profileFirst).toBe(true)
})
