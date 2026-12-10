// A hit's receipt names what the damage calculation could not account for, in the UI's own words (A2): the gap
// arrives as a kind, not a sentence, and the page words it from the locale.
import { BOSS2, expect, fixture, isPhone, open, pick, players, plotOf, show, tab, test, toAnalysis } from './lib'
import { L } from './text'

test(`fight ${BOSS2}: a receipt words its gap from the locale`, async ({ page }) => {
  const f = fixture(BOSS2)
  // The hit with a "many coefficients" gap that stands furthest in time from the player's other hits, so a click
  // lands on it alone.
  const gap = (h: { calc?: { missing: { kind: string }[] } | null }) =>
    h.calc?.missing.some((m) => m.kind === 'manyCoefs') ?? false
  let best: { who: number; t: number; amount: number; room: number } | undefined
  for (const e of f.hits)
    for (const h of e.log.hits.filter(gap)) {
      const room = Math.min(...e.log.hits.filter((o) => o !== h).map((o) => Math.abs(o.t - h.t)))
      if (!best || room > best.room) best = { who: e.who[0]!, t: h.t, amount: h.amount, room }
    }
  expect(best, 'a hit with a many-coefficients gap in the fixture').toBeDefined()
  const who = players(BOSS2).find((p) => p.id === best!.who)!

  await open(page, { fights: [BOSS2] })
  await show(page, BOSS2)
  await toAnalysis(page)
  await pick(page, who.name)
  await tab(page, L('analysis.hitsTab'))
  const { x, y } = (await plotOf(page.locator('main [role=tabpanel][data-state=active] canvas'))).at(
    best!.t,
    best!.amount,
  )
  if (isPhone(page)) await page.touchscreen.tap(x, y)
  else await page.mouse.click(x, y)
  const receipt = page.locator('main section', { hasText: L('analysis.damageBreakdown') })
  await expect(receipt).toContainText(best!.amount.toLocaleString('en-US'))
  await expect(receipt).toContainText(L('analysis.unresolved', { m: L('analysis.gapManyCoefs') }))
  await expect(receipt).not.toContainText('manyCoefs')
})
