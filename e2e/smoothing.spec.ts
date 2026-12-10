// The chart's curve smoothing: windows under a second (0.25 and 0.5) draw curves of their own, from a fight whose
// chart points are a quarter second wide (the saved fights' are a second, which no window under it can tell apart).
import { BOSS, expect, fixture, open, settle, show, test } from './lib'
import { L } from './text'

const WIN = [0.25, 0.5, 1] as const
/** One point split in four, unevenly, so the shorter the window the more the curve shows of it. */
const SPLIT = [0.55, 0.05, 0.3, 0.1]

/** The fight with its chart points a quarter of a second wide. */
function quarter() {
  const f = fixture(BOSS)
  const cut = (tl: number[]) => tl.flatMap((x) => SPLIT.map((w) => Math.round(x * w)))
  const cutHits = (tl: [number, number][]) =>
    tl.flatMap(([h, c]) => SPLIT.map((w): [number, number] => [Math.round(h * w), Math.round(c * w)]))
  for (const fr of f.frames) {
    const v = fr.view
    v.step = 0.25
    v.timeline = cut(v.timeline)
    v.hitTimeline = cutHits(v.hitTimeline)
    for (const a of v.actors) {
      a.timeline = cut(a.timeline)
      if (a.hitTimeline) a.hitTimeline = cutHits(a.hitTimeline)
    }
  }
  return f
}

test('windows under a second smooth the chart differently', async ({ page }, info) => {
  const body = JSON.stringify(quarter())
  await page.route('**/e2e/fixtures/102.json', (r) => r.fulfill({ contentType: 'application/json', body }))
  const shots: Record<number, Buffer> = {}
  // One page load: the dev server's style sheet reloads itself as other pages bring in new classes, and a page
  // navigated away from just then fails the import (WebKit) and trips the test's check for errors on the page.
  // A viewer keeps its own choice (the host's would be applied over it), set here through the prefs store.
  await open(page, { viewer: true })
  await show(page, BOSS)
  const chart = page.locator('canvas[touch-pan-y]').first()
  await expect(chart).toBeVisible()
  for (const secs of WIN) {
    await page.evaluate(
      (s) =>
        (document.querySelector('#app') as any).__vue_app__.config.globalProperties.$pinia._s
          .get('prefs')
          .setPrefs({ smoothSecs: s }),
      secs,
    )
    await settle(page)
    shots[secs] = await chart.screenshot()
    await info.attach(`chart-${secs}s`, { body: shots[secs], contentType: 'image/png' })
  }
  expect(shots[0.25]!.equals(shots[0.5]!), '0.25 s is not 0.5 s').toBe(false)
  expect(shots[0.5]!.equals(shots[1]!), '0.5 s is not 1 s').toBe(false)
  expect(shots[0.25]!.equals(shots[1]!), '0.25 s is not 1 s').toBe(false)
})

test('the viewer offers 0.25 and 0.5 seconds and keeps the choice', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: L('common.combat') }).click()
  await page.getByRole('combobox', { name: L('settings.fights.smoothing') }).click()
  for (const n of [0.25, 0.5, 1, 3, 5].map((n) => L('common.secondsN', { n })))
    await expect(page.getByRole('option', { name: n, exact: true })).toBeVisible()
  await page.getByRole('option', { name: L('common.secondsN', { n: 0.25 }), exact: true }).click()
  expect(await page.evaluate(() => localStorage.getItem('mmk.smoothSecs'))).toBe('0.25')
})
