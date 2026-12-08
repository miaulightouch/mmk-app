// Swiping sideways over a tabbed page's content (phone layouts, under 640px) goes to the previous or next tab; only a
// clearly sideways swipe does, and not one over a chart, which has gestures of its own.
import type { Page } from '@playwright/test'
import { expect, open, show, test, toAnalysis, BOSS } from './lib'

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
}

test.beforeEach(async ({ page }) => {
  test.skip((page.viewportSize()?.width ?? 0) >= 640, 'phones held upright only')
})

test('progress: swipe over the list goes to the next and previous tab', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/progress'))
  const tab = (name: string) => page.getByRole('tab', { name })
  await expect(tab('每日')).toHaveAttribute('aria-selected', 'true')
  const list = '[data-kind=daily] [data-mission]'
  await swipe(page, list, -150, 10)
  await expect(tab('每週')).toHaveAttribute('aria-selected', 'true')
  await expect(page.locator('[data-kind=weekly]')).toBeVisible()
  await swipe(page, '[data-kind=weekly] [data-mission]', 150, -10)
  await expect(tab('每日')).toHaveAttribute('aria-selected', 'true')
  // Before the first: stays.
  await swipe(page, list, 150)
  await expect(tab('每日')).toHaveAttribute('aria-selected', 'true')
  // Mostly up or down, or too short: stays.
  await swipe(page, list, -100, 90)
  await swipe(page, list, -30)
  await expect(tab('每日')).toHaveAttribute('aria-selected', 'true')
  // From the screen's edge: the browser's own.
  await swipe(page, list, -150, 0, { x: 4, y: 300 })
  await expect(tab('每日')).toHaveAttribute('aria-selected', 'true')
})

test('settings: swipe goes through the tabs', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('tab', { name: '顯示' })).toHaveAttribute('aria-selected', 'true')
  await swipe(page, 'main h3', -150)
  await expect(page.getByRole('tab', { name: '顯示' })).toHaveAttribute('aria-selected', 'false')
  await expect(page.getByRole('tab', { selected: true })).toHaveCount(1)
  await swipe(page, 'main h3', 150)
  await expect(page.getByRole('tab', { name: '顯示' })).toHaveAttribute('aria-selected', 'true')
})

test('analysis: swipe changes the tab, but not over a chart', async ({ page }) => {
  await open(page)
  await show(page, BOSS)
  await toAnalysis(page)
  const tab = (name: string) => page.getByRole('tab', { name })
  await expect(tab('名單')).toHaveAttribute('aria-selected', 'true')
  await swipe(page, 'main table', -150)
  await expect(tab('走勢')).toHaveAttribute('aria-selected', 'true')
  const canvas = 'main [role=tabpanel][data-state=active] canvas'
  await page.locator(canvas).first().waitFor()
  await swipe(page, canvas, -150)
  await expect(tab('走勢')).toHaveAttribute('aria-selected', 'true')
  await swipe(page, 'main [role=tabpanel][data-state=active]', 150)
  await expect(tab('名單')).toHaveAttribute('aria-selected', 'true')
})
