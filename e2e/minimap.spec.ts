// The minimap panel over the game (src/overlay/MinimapApp.vue; on the page of src/overlay/StageApp.vue): nothing is drawn until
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
  await page.waitForFunction(
    () => '__fixtureEmit' in window && (window as unknown as { __overlayReady?: boolean }).__overlayReady,
  )
  await page.evaluate(
    (v) => (window as unknown as { __fixtureEmit: (k: string, p: unknown) => void }).__fixtureEmit('minimap', v),
    v,
  )
}

test('the minimap draws once we are placed: wedge, party, chests and orbs in range', async ({ page }) => {
  await page.goto('/?fixture=102&overlayOn=minimap#/overlay/stage')
  await expect(page.locator('[data-panel="minimap"] [data-overlay-handle]')).toBeVisible()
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

  // Pinning takes the handle away without moving the map: the panel keeps its top, so the drawing must too.
  const top = async () => (await page.locator('[data-minimap] > svg').boundingBox())!.y
  const before = await top()
  await page.locator('[data-panel="minimap"] [data-overlay-pin]').click()
  await expect(page.locator('[data-panel="minimap"] [data-overlay-handle]')).toHaveCount(0)
  expect(await top()).toBe(before)
  await expect(page.locator('[data-minimap-ring]')).toHaveCount(0)
  await expect(page.locator('[data-minimap-wedge]')).toHaveCount(1)
})

test('chests and orbs stay off unless the settings ask', async ({ page }) => {
  await page.goto('/?fixture=102&minimapOn#/overlay/stage')
  await send(page, view)
  // The party is marked by default.
  await expect(page.locator('[data-minimap-mate]')).toHaveCount(2)
  await expect(page.locator('[data-minimap-chest]')).toHaveCount(0)
  await expect(page.locator('[data-minimap-orb]')).toHaveCount(0)
})

test('the wedge turns the short way round, frame by frame over the time between headings', async ({ page }) => {
  // The page's clock is the test's: the time between two headings is what the test lets pass, not how long it took.
  // Stopped before the page opens, at a time well ahead (an hour) of the clock's start, so however slow the runner
  // the pause is never in the past; the page then runs only as far as the test moves the clock.
  const start = Date.parse('2026-01-01T00:00:00Z')
  await page.clock.install({ time: start })
  await page.clock.pauseAt(start + 3_600_000)
  await page.goto('/?fixture=102&minimapOn#/overlay/stage')
  // The page's own timers run only as the clock is moved: a frame at a time until the panel is ready. Checked often and
  // for long, as a slow runner loads the page's modules slowly too (the clock does not move them).
  await expect
    .poll(
      async () => {
        await page.clock.runFor(16)
        return page.evaluate(() => (window as unknown as { __overlayReady?: boolean }).__overlayReady ?? false)
      },
      {
        message: 'the panel was not ready after 30 s of checks, each moving the stopped clock one 16 ms frame',
        intervals: [50],
        timeout: 30_000,
      },
    )
    .toBe(true)
  const wedge = page.locator('[data-minimap-wedge]')
  const deg = (d: number) => (d * Math.PI) / 180
  const at = (d: number): MapView => ({ ...view, me: { x: 100, y: 200, heading: deg(d) } })
  /** The angle the wedge is turned to (degrees), from its style; and whether the browser animates it on its own. */
  const turned = async () => {
    const s = (await wedge.getAttribute('style')) ?? ''
    const a = Number(s.match(/rotate\((-?[\d.e-]+)rad\)/)?.[1])
    return { deg: Math.round((a * 180) / Math.PI), transition: s.includes('transition') }
  }
  // Exactly 100 ms between the first heading and the next, by the page's clock.
  await send(page, at(350))
  await expect(wedge).toHaveCount(1)
  // The first heading is drawn at once, and never by a transition (it would redraw at the screen's rate).
  expect(await turned()).toEqual({ deg: 350, transition: false })
  await page.clock.runFor(100)
  await send(page, at(10))
  // 350° to 10° is 20° on (to 370°), not 340° back; over the time since the last heading, a step a frame (30 fps by
  // default: 33 ms): half way through, the frame at 33 ms is shown (350° + 20° × 33/100 ≈ 357°).
  await page.clock.runFor(50)
  expect(await turned()).toEqual({ deg: 357, transition: false })
  await page.clock.runFor(60)
  await expect.poll(async () => (await turned()).deg).toBe(370)
  await page.clock.resume()
  // And back across north: 10° to 340° is 30° back (to 340° from 370°).
  await send(page, at(340))
  await expect.poll(async () => (await turned()).deg).toBe(340)
})
