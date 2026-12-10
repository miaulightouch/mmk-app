// What a fight's lists and marks leave out (meter/src/view.rs, fight.rs, hits.rs: each past a limit) is said where
// they are shown: the meter's skill and target lists and chart, and the analysis page's list, trend, hits and timeline.
import { EFFECTS, expect, fixture, open, pick, players, settle, show, tab, test, toAnalysis } from './lib'
import { L, pattern } from './text'

const N = { breaks: 7, skills: 2, targets: 3, casts: 4, actors: 5, hits: 6, effects: 8 }

/** The fight with something left out of each list. */
function cut() {
  const f = fixture(EFFECTS)
  for (const fr of f.frames) {
    fr.view.breaksLeftOut = N.breaks
    for (const a of fr.view.actors)
      Object.assign(a, { skillsLeftOut: N.skills, targetsLeftOut: N.targets, castsLeftOut: N.casts })
  }
  f.detail.actorsLeftOut = N.actors
  for (const h of f.hits) Object.assign(h.log, { hitsLeftOut: N.hits, effectsLeftOut: N.effects })
  return f
}

test('what a list leaves out is said where it is shown', async ({ page }, info) => {
  const body = JSON.stringify(cut())
  await page.route(`**/e2e/fixtures/${EFFECTS}.json`, (r) => r.fulfill({ contentType: 'application/json', body }))
  await open(page, { fights: [EFFECTS] })
  await show(page, EFFECTS)
  const notes = page.locator('[data-left-out]')
  // Everyone in the ranking summed: each actor's left out, added up.
  await expect(notes.filter({ hasText: pattern('meter.skillsLeftOut') })).toBeVisible()
  await expect(notes.filter({ hasText: L('chart.breaksLeftOut', { n: N.breaks }) })).toBeVisible()
  await expect(notes.filter({ hasText: pattern('chart.castsLeftOut') })).toBeVisible()
  await info.attach('meter', { body: await page.screenshot(), contentType: 'image/png' })
  await page.getByRole('switch', { name: L('meter.switchBreakdown') }).click()
  await settle(page)
  await expect(notes.filter({ hasText: pattern('meter.targetsLeftOut') })).toBeVisible()

  await toAnalysis(page)
  await expect(notes.filter({ hasText: L('analysis.actorsLeftOut', { n: N.actors }) }).first()).toBeVisible()
  const who = players(EFFECTS).find((p) => p.hits)!
  await pick(page, who.name)
  await expect(notes.filter({ hasText: L('chart.breaksLeftOut', { n: N.breaks }) })).toBeVisible()
  await tab(page, L('analysis.hitsTab'))
  await expect(notes.filter({ hasText: L('analysis.hitsLeftOut', { n: N.hits }) })).toBeVisible()
  await expect(notes.filter({ hasText: L('analysis.effectsLeftOut', { n: N.effects }) })).toBeVisible()
  await expect(notes.filter({ hasText: L('chart.breaksLeftOut', { n: N.breaks }) })).toBeVisible()
  await info.attach('analysis-hits', { body: await page.screenshot(), contentType: 'image/png' })
  await tab(page, L('analysis.timeline'))
  await expect(notes.filter({ hasText: L('chart.castsLeftOut', { n: N.casts }) })).toBeVisible()
})

test('with nothing left out, nothing is said', async ({ page }) => {
  await open(page, { fights: [EFFECTS] })
  await show(page, EFFECTS)
  await expect(page.locator('[data-left-out]')).toHaveCount(0)
  await toAnalysis(page)
  const who = players(EFFECTS).find((p) => p.hits)!
  await pick(page, who.name)
  for (const t of [L('analysis.hitsTab'), L('analysis.timeline')]) {
    await tab(page, t)
    await expect(page.locator('[data-left-out]')).toHaveCount(0)
  }
})
