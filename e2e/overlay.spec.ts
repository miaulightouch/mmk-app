// The window over the game (src/overlay/StageApp.vue; its window: src-tauri/src/overlay.rs) and the notices' panel on
// it: a panel not pinned has a handle to drag it by and a button to pin it, and takes the mouse all over; pinned, only
// what it shows is left and the mouse goes through it but for each notice's close button. A panel stays inside the
// window (the game's drawing area), and those that show the game's view go while the game is not in front.
import type { Page } from '@playwright/test'
import { expect, test } from './lib'
import { L } from './text'

type W = {
  __fixtureEmit: (k: string, p: unknown) => void
  __overlayHits?: { rects: number[][]; hold: boolean }
  __overlayPlaced?: Record<string, unknown>[]
}

const ready = (page: Page) =>
  page.waitForFunction(
    () => '__fixtureEmit' in window && (window as unknown as { __overlayReady?: boolean }).__overlayReady,
  )

const send = (page: Page, title: string) =>
  page.evaluate((title) => {
    ;(window as unknown as W).__fixtureEmit('notify', {
      id: 0,
      kind: 'altering',
      at: Date.now() / 1000,
      character: '冒險家',
      title,
      body: '冒險家・皮革加工',
      quiet: false,
      channels: ['overlay'],
      failed: [],
    })
  }, title)

/** What the page last told the app takes the mouse. */
const hits = (page: Page) =>
  page.evaluate((): [number[][], boolean] => {
    const h = (window as unknown as W).__overlayHits
    return [h?.rects ?? [], h?.hold ?? false]
  })

test('the notices panel: placed by its handle, pinned, then only the notices', async ({ page }) => {
  await page.goto('/?fixture=102#/overlay/stage')
  const panel = page.locator('[data-panel="notice"]')
  const handle = panel.locator('[data-overlay-handle]')
  await expect(handle).toBeVisible()
  await expect(panel.locator('[data-overlay-sample]')).toBeVisible()
  await ready(page)

  await send(page, '加工完成：皮革')
  await send(page, L('notice.daily.title'))
  const toasts = panel.locator('[data-overlay-toast]')
  await expect(toasts).toHaveCount(2)
  await expect(panel.locator('[data-overlay-sample]')).toHaveCount(0)
  await toasts
    .first()
    .getByRole('button', { name: L('common.close') })
    .click()
  await expect(toasts).toHaveCount(1)
  // Not pinned: the whole panel takes the mouse.
  const box = (await panel.boundingBox())!
  await expect
    .poll(async () => (await hits(page))[0])
    .toEqual([[box.x, box.y, box.width, box.height].map((v) => expect.closeTo(v, 0))])

  // Pinning does not move the notices (the handle is under them; the panel keeps its top).
  const top = (await toasts.first().boundingBox())!.y
  await panel.locator('[data-overlay-pin]').click()
  await expect(handle).toHaveCount(0)
  expect((await toasts.first().boundingBox())!.y).toBe(top)
  await expect(toasts).toHaveCount(1)
  // Pinned: only the close button takes the mouse.
  const close = (await toasts
    .first()
    .getByRole('button', { name: L('common.close') })
    .boundingBox())!
  await expect
    .poll(async () => (await hits(page))[0])
    .toEqual([[close.x, close.y, close.width, close.height].map((v) => expect.closeTo(v, 0))])
  const placed = await page.evaluate(() => (window as unknown as W).__overlayPlaced)
  expect(placed?.at(-1)).toMatchObject({ widget: 'notice', pinned: true })
})

test('a panel is dragged by its handle, kept inside the window, and the drag holds the mouse', async ({ page }) => {
  await page.goto('/?fixture=102#/overlay/stage')
  const panel = page.locator('[data-panel="notice"]')
  const handle = panel.locator('[data-overlay-handle]')
  await expect(handle).toBeVisible()
  await ready(page)
  const vp = page.viewportSize()!
  const from = (await handle.boundingBox())!
  const size = (await panel.boundingBox())!
  // Its corner: the top right.
  expect(size.x + size.width).toBeCloseTo(vp.width - 16, 0)
  expect(size.y).toBeCloseTo(16, 0)

  await page.mouse.move(from.x + 10, from.y + 10)
  await page.mouse.down()
  await page.mouse.move(from.x - 300, from.y + 200, { steps: 5 })
  await expect.poll(async () => (await hits(page))[1]).toBe(true)
  await page.mouse.up()
  await expect.poll(async () => (await hits(page))[1]).toBe(false)
  const moved = (await panel.boundingBox())!
  // As far as the window lets it (a phone-sized one is narrower than the move).
  expect(moved.x).toBeCloseTo(Math.max(0, size.x - 310), 0)
  expect(moved.y).toBeCloseTo(size.y + 190, 0)
  const placed = (await page.evaluate(() => (window as unknown as W).__overlayPlaced))!.at(-1) as Record<string, number>
  expect(placed).toMatchObject({ widget: 'notice', pinned: false })
  expect(placed.relX! * vp.width).toBeCloseTo(moved.x, 0)
  expect(placed.relY! * vp.height).toBeCloseTo(moved.y, 0)

  // Dragged far beyond the window: it stops at its edge.
  const h2 = (await handle.boundingBox())!
  await page.mouse.move(h2.x + 10, h2.y + 10)
  await page.mouse.down()
  await page.mouse.move(-500, vp.height + 500, { steps: 5 })
  await page.mouse.up()
  const edge = (await panel.boundingBox())!
  expect(edge.x).toBeCloseTo(0, 0)
  expect(edge.y + edge.height).toBeCloseTo(vp.height, 0)
})

test('the panels of the game view go while the game is not in front; a notice stays', async ({ page }) => {
  await page.goto('/?fixture=102&overlayAll#/overlay/stage')
  for (const w of ['notice', 'minimap', 'meter', 'altering'])
    await expect(page.locator(`[data-panel="${w}"]`)).toBeVisible()
  await ready(page)
  // Not pinned they stay (so they can be placed); pinned they go with the game.
  await page.evaluate(() => (window as unknown as W).__fixtureEmit('stage', { front: false, height: 0 }))
  await expect(page.locator('[data-panel="minimap"]')).toBeVisible()
  await page.locator('[data-panel="minimap"] [data-overlay-pin]').click()
  await expect(page.locator('[data-panel="minimap"]')).toHaveCount(0)
  await expect(page.locator('[data-panel="notice"]')).toBeVisible()
  await page.evaluate(() => (window as unknown as W).__fixtureEmit('stage', { front: true, height: 0 }))
  await expect(page.locator('[data-panel="minimap"]')).toBeVisible()
})

test('a notice goes after the seconds the settings say', async ({ page }) => {
  await page.clock.install()
  await page.clock.resume()
  await page.goto('/?fixture=102#/overlay/stage')
  await ready(page)
  await send(page, '加工完成：皮革')
  await expect(page.locator('[data-overlay-toast]')).toHaveCount(1)
  await page.clock.fastForward(9000)
  await expect(page.locator('[data-overlay-toast]')).toHaveCount(0)
})

test('the ranking set to show only in a fight goes while none is going on', async ({ page }) => {
  // Not the altering panel: on a small window its corner overlaps the ranking's pin.
  await page.goto('/?fixture=102&overlayOn=meter,minimap#/overlay/stage')
  await ready(page)
  const meter = page.locator('[data-panel="meter"]')
  await meter.locator('[data-overlay-pin]').click()
  await page.evaluate(() => (window as unknown as W).__fixtureEmit('stage', { front: true, combat: false, height: 0 }))
  await expect(meter).toBeVisible()
  // The setting, saved as the settings page saves it; the app then tells the panels.
  await page.evaluate(async () => {
    // The module the page runs (the dev server serves it once per page), as e2e/lib.ts app() reaches the stores.
    const path = '/src/lib/backend.ts'
    const { api } = (await import(/* @vite-ignore */ path)) as typeof import('../src/lib/backend')
    const c = await api.getConfig()
    await api.setConfig({ overlay: { ...c.overlay, meter: { ...c.overlay.meter, combatOnly: true } } })
    ;(window as unknown as W).__fixtureEmit('overlay', null)
  })
  await expect(meter).toHaveCount(0)
  await expect(page.locator('[data-panel="minimap"]')).toBeVisible()
  await page.evaluate(() => (window as unknown as W).__fixtureEmit('stage', { front: true, combat: true, height: 0 }))
  await expect(meter).toBeVisible()
  await page.evaluate(() => (window as unknown as W).__fixtureEmit('stage', { front: true, combat: false, height: 0 }))
  await expect(meter).toHaveCount(0)
})
