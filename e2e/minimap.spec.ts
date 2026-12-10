// The minimap window over the game (src/overlay/MinimapApp.vue; its window: src-tauri/src/overlay.rs): nothing is drawn until
// the game has told where we are; then our wedge, our party (one beyond the circle sits on its edge, hollow), and the
// chests and orbs in view when the settings ask. North is up. Placed: a ring and a handle; pinned: only the marks.
import type { Page } from '@playwright/test'
import { expect, test } from './lib'
import type { MapView } from '../src/types'

const view: MapView = {
  me: { x: 100, y: 200, heading: Math.PI / 2 },
  party: [
    { name: '友一', at: { x: 110, y: 210, heading: null } },
    { name: '遠方', at: { x: 300, y: 200, heading: null } },
  ],
  props: [
    { kind: 'chest', key: 1, x: 95, y: 195 },
    { kind: 'questOrb', key: 2, x: 120, y: 190 },
    { kind: 'chest', key: 1, x: 500, y: 500 },
  ],
}

const send = async (page: Page, v: MapView) => {
  await page.waitForFunction(() => '__fixtureEmit' in window && (window as unknown as { __overlayReady?: boolean }).__overlayReady)
  await page.evaluate(
    (v) => (window as unknown as { __fixtureEmit: (k: string, p: unknown) => void }).__fixtureEmit('minimap', v),
    v,
  )
}

test('the minimap draws once we are placed: wedge, party, chests and orbs in range', async ({ page }) => {
  await page.goto('/?fixture=102&minimapAll#/overlay/minimap')
  await expect(page.locator('[data-overlay-handle]')).toBeVisible()
  await expect(page.locator('[data-minimap-ring]')).toBeVisible()
  // Not placed: nothing drawn.
  await send(page, { me: null, party: [], props: [] })
  await expect(page.locator('[data-minimap-wedge]')).toHaveCount(0)

  await send(page, view)
  await expect(page.locator('[data-minimap-wedge]')).toHaveCount(1)
  await expect(page.locator('[data-minimap-mate]')).toHaveCount(2)
  // The near chest and orb where they are; the far chest on the circle's edge, the way it is (north east of us).
  await expect(page.locator('[data-minimap-chest]')).toHaveCount(2)
  await expect(page.locator('[data-minimap-orb]')).toHaveCount(1)
  const edge = page.locator('[data-minimap-chest][data-far]')
  await expect(edge).toHaveCount(1)
  const [ex = NaN, ey = NaN] = ((await edge.getAttribute('transform')) ?? '').match(/-?[\d.]+/g)!.map(Number)
  expect(Math.hypot(ex, ey)).toBeCloseTo(96, 0)
  expect(ex).toBeGreaterThan(0)
  expect(ey).toBeLessThan(0)

  // North is up, east is right: the party member 10 m north east of us is above and right of the centre.
  const near = page.locator('[data-minimap-mate] circle').first()
  const [cx, cy] = [Number(await near.getAttribute('cx')), Number(await near.getAttribute('cy'))]
  expect(cx).toBeGreaterThan(0)
  expect(cy).toBeLessThan(0)
  // The one beyond the circle sits on its edge, hollow.
  const far = page.locator('[data-minimap-mate] circle').nth(1)
  expect(Math.hypot(Number(await far.getAttribute('cx')), Number(await far.getAttribute('cy')))).toBeLessThanOrEqual(96)
  await expect(far).toHaveClass(/fill-none/)

  // Pinning takes the handle away without moving the map: the window keeps its top, so the drawing must too.
  const top = async () => (await page.locator('[data-minimap] > svg').boundingBox())!.y
  const before = await top()
  await page.locator('[data-overlay-pin]').click()
  await expect(page.locator('[data-overlay-handle]')).toHaveCount(0)
  expect(await top()).toBe(before)
  await expect(page.locator('[data-minimap-ring]')).toHaveCount(0)
  await expect(page.locator('[data-minimap-wedge]')).toHaveCount(1)
})

test('chests and orbs stay off unless the settings ask', async ({ page }) => {
  await page.goto('/?fixture=102#/overlay/minimap')
  await send(page, view)
  // The party is marked by default.
  await expect(page.locator('[data-minimap-mate]')).toHaveCount(2)
  await expect(page.locator('[data-minimap-chest]')).toHaveCount(0)
  await expect(page.locator('[data-minimap-orb]')).toHaveCount(0)
})
