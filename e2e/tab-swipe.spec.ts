// Swiping sideways over a tabbed page's content (phone layouts, under 640px) goes to the previous or next tab; only a
// clearly sideways swipe does, and not one over a chart, which has gestures of its own.
import type { Page } from '@playwright/test'
import { expect, open, settle, show, test, toAnalysis, BOSS } from './lib'
import { L } from './text'

/** A one-finger swipe from (x, y) by (dx, dy) over the element `sel` picks (its centre when x and y are left out),
 * as touch events: what the page listens to, the same in every engine. */
async function swipe(page: Page, sel: string, dx: number, dy = 0, at?: { x: number; y: number }) {
  await page.evaluate(
    ({ sel, dx, dy, at }) => {
      const el = document.querySelector(sel)!
      const r = el.getBoundingClientRect()
      const x = at?.x ?? r.left + r.width / 2
      const y = at?.y ?? r.top + r.height / 2
      const fire = (type: string, px: number, py: number) => {
        const e = new Event(type, { bubbles: true, cancelable: true })
        const t = { clientX: px, clientY: py, identifier: 1, target: el }
        const list = type === 'touchend' ? [] : [t]
        Object.defineProperties(e, {
          touches: { value: list },
          changedTouches: { value: [t] },
        })
        el.dispatchEvent(e)
      }
      fire('touchstart', x, y)
      fire('touchmove', x + dx / 2, y + dy / 2)
      fire('touchend', x + dx, y + dy)
    },
    { sel, dx, dy, at },
  )
  // The page slides to its new place first; a touch in the meantime is not taken.
  await page.waitForFunction(() => document.getAnimations().length === 0)
}

test.beforeEach(async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) >= 640, 'phones held upright only')
})

test('progress: swipe over the list goes to the next and previous tab', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/progress'))
  const tab = (name: string) => page.getByRole('tab', { name })
  await expect(tab(L('common.daily'))).toHaveAttribute('aria-selected', 'true')
  const list = '[data-kind=daily] [data-mission]'
  await swipe(page, list, -150, 10)
  await expect(tab(L('common.weekly'))).toHaveAttribute('aria-selected', 'true')
  await expect(page.locator('[data-kind=weekly]')).toBeVisible()
  await swipe(page, '[data-kind=weekly] [data-mission]', 150, -10)
  await expect(tab(L('common.daily'))).toHaveAttribute('aria-selected', 'true')
  // Before the first: stays.
  await swipe(page, list, 150)
  await expect(tab(L('common.daily'))).toHaveAttribute('aria-selected', 'true')
  // Mostly up or down, or too short: stays.
  await swipe(page, list, -100, 90)
  await swipe(page, list, -30)
  await expect(tab(L('common.daily'))).toHaveAttribute('aria-selected', 'true')
  // From the screen's edge: the browser's own.
  await swipe(page, list, -150, 0, { x: 4, y: 300 })
  await expect(tab(L('common.daily'))).toHaveAttribute('aria-selected', 'true')
})

test('settings: swipe goes through the tabs', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('tab', { name: L('common.display') })).toHaveAttribute('aria-selected', 'true')
  await swipe(page, 'main h3', -150)
  await expect(page.getByRole('tab', { name: L('common.display') })).toHaveAttribute('aria-selected', 'false')
  await expect(page.getByRole('tab', { selected: true })).toHaveCount(1)
  await swipe(page, 'main h3', 150)
  await expect(page.getByRole('tab', { name: L('common.display') })).toHaveAttribute('aria-selected', 'true')
})

test('analysis: swipe changes the tab, but not over a chart', async ({ page }) => {
  await open(page)
  await show(page, BOSS)
  await toAnalysis(page)
  const tab = (name: string) => page.getByRole('tab', { name })
  await expect(tab(L('analysis.roster'))).toHaveAttribute('aria-selected', 'true')
  await swipe(page, 'main table', -150)
  await expect(tab(L('analysis.trend'))).toHaveAttribute('aria-selected', 'true')
  const canvas = 'main [role=tabpanel][data-state=active] canvas'
  await page.locator(canvas).first().waitFor()
  await swipe(page, canvas, -150)
  await expect(tab(L('analysis.trend'))).toHaveAttribute('aria-selected', 'true')
  await swipe(page, 'main [role=tabpanel][data-state=active]', 150)
  await expect(tab(L('analysis.roster'))).toHaveAttribute('aria-selected', 'true')
})

test('a new tab starts at its top, and the tabs stay in view while scrolling', async ({ page }) => {
  // Short, so the combat tab is longer than the screen at every size.
  const { width, height } = page.viewportSize()!
  await page.setViewportSize({ width, height: Math.min(height, 420) })
  await open(page)
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('tab', { name: L('common.display') })).toHaveAttribute('aria-selected', 'true')
  await page.getByRole('tab', { name: L('common.combat') }).click()
  // The page's own scroller (the settings' list under their tab row) scrolled down; a tapped tab starts at the top.
  const scrolled = () =>
    page.evaluate(
      () =>
        [...document.querySelectorAll<HTMLElement>('main *')].filter(
          (n) => /auto|scroll/.test(getComputedStyle(n).overflowY) && n.scrollTop > 0,
        ).length,
    )
  await page.evaluate(() => {
    for (const n of document.querySelectorAll<HTMLElement>('main *'))
      if (/auto|scroll/.test(getComputedStyle(n).overflowY) && n.scrollHeight > n.clientHeight) n.scrollTop = 9999
  })
  expect(await scrolled(), 'the combat tab is longer than the screen').toBeGreaterThan(0)
  const strip = page.getByRole('tablist')
  const top = (await strip.boundingBox())!.y
  await page.getByRole('tab', { name: L('viewerSettings.connection') }).click()
  await expect(page.getByRole('tab', { name: L('viewerSettings.connection') })).toHaveAttribute('aria-selected', 'true')
  await expect.poll(scrolled).toBe(0)
  expect((await strip.boundingBox())!.y, 'tab row stays put').toBe(top)

  // Analysis: the page scrolls, with the tabs on top of it; a tab opened from below starts at the top.
  await show(page, BOSS)
  await toAnalysis(page)
  const main = page.locator('main')
  await page.locator('main table').first().waitFor()
  await settle(page)
  const header = page.getByRole('tablist', { name: L('analysis.analysis') })
  const before = (await header.boundingBox())!.y
  await main.evaluate((n) => (n.scrollTop = 9999))
  expect(await main.evaluate((n) => n.scrollTop), 'the list is longer than the screen').toBeGreaterThan(0)
  expect((await header.boundingBox())!.y, 'the tabs stay in view').toBe(before)
  await page.getByRole('tab', { name: L('analysis.trend') }).click()
  await expect.poll(() => main.evaluate((n) => n.scrollTop)).toBe(0)
})

/**
 * The touch events of a drag in steps, one at a time, so the page can be looked at between them. Each step comes
 * STEP_MS after the one before by the events' own time (`timeStamp`, what src/lib/tabSwipe.ts reads a flick's speed
 * from), however long the test takes between them: slowly, as a finger goes, since a quick one is a flick, which
 * turns the page at any length.
 */
async function finger(page: Page, sel: string) {
  await page.evaluate(
    ([sel, STEP_MS]) => {
      const el = document.querySelector(sel)!
      const r = el.getBoundingClientRect()
      const w = window as unknown as { __f: { x: number; y: number; move(dx: number): void; end(dx: number): void } }
      const x = r.left + r.width / 2
      const y = r.top + r.height / 2
      let at = performance.now()
      const fire = (type: string, px: number) => {
        const e = new Event(type, { bubbles: true, cancelable: true })
        const t = { clientX: px, clientY: y, identifier: 1, target: el }
        if (type !== 'touchstart') at += STEP_MS
        Object.defineProperties(e, {
          touches: { value: type === 'touchend' ? [] : [t] },
          changedTouches: { value: [t] },
          timeStamp: { value: at },
        })
        el.dispatchEvent(e)
      }
      w.__f = { x, y, move: (dx) => fire('touchmove', x + dx), end: (dx) => fire('touchend', x + dx) }
      fire('touchstart', x)
    },
    [sel, STEP_MS] as const,
  )
}
const STEP_MS = 150
const step = async (page: Page, how: 'move' | 'end', dx: number) => {
  await page.evaluate(
    ([how, dx]) => (window as unknown as { __f: Record<string, (n: number) => void> }).__f[how]!(dx as number),
    [how, dx] as const,
  )
}
const offset = (page: Page, sel: string) =>
  page.evaluate((sel) => new DOMMatrix(getComputedStyle(document.querySelector(sel)!).transform).m41, sel)

test('the content follows the finger, then turns the page or springs back', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/progress'))
  const item = '[data-kind=daily] [data-mission]'
  await page.locator(item).first().waitFor()
  await settle(page)
  const cards = '[data-kind=daily]'
  const grid = await page.evaluate((c) => {
    const g = document.querySelector(c)!.parentElement!
    g.setAttribute('data-pane', '')
    return true
  }, cards)
  expect(grid).toBe(true)
  const tab = (name: string) => page.getByRole('tab', { name })
  // Dragging: the content is where the finger is, and the tab has not changed yet.
  await finger(page, item)
  await step(page, 'move', -40)
  await step(page, 'move', -90)
  expect(await offset(page, '[data-pane]')).toBeCloseTo(-90, 0)
  await expect(tab(L('common.daily'))).toHaveAttribute('aria-selected', 'true')
  // Let go short of a turn: back to where it was.
  await step(page, 'end', -90)
  await expect.poll(() => offset(page, '[data-pane]')).toBe(0)
  await expect(tab(L('common.daily'))).toHaveAttribute('aria-selected', 'true')
  // Before the first tab the content gives only a little.
  await finger(page, item)
  await step(page, 'move', 100)
  const damped = await offset(page, '[data-pane]')
  expect(damped).toBeGreaterThan(0)
  expect(damped).toBeLessThan(50)
  await step(page, 'end', 100)
  await expect.poll(() => offset(page, '[data-pane]')).toBe(0)
  await expect(tab(L('common.daily'))).toHaveAttribute('aria-selected', 'true')
  // Far enough: the next tab comes in, and the content settles at rest.
  await finger(page, item)
  await step(page, 'move', -60)
  await step(page, 'move', -200)
  await step(page, 'end', -200)
  await expect(tab(L('common.weekly'))).toHaveAttribute('aria-selected', 'true')
  await expect.poll(() => offset(page, '[data-pane]')).toBe(0)
})
