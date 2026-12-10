// The meter page on saved fights: the ranking, the skill table beside it, the number cards and the replay bar.
import {
  BOSS,
  BOSS2,
  DUNGEON,
  FONTS,
  expect,
  measureCards,
  checkSkills,
  measureRanking,
  measureReplayBar,
  open,
  setExact,
  settle,
  show,
  sweep,
  test,
  unknown,
} from './lib'
import { L } from './text'

const RANK = { head: [L('common.share'), L('common.character')], who: 'td div[h-5] > span' }

/** The rules for a table of rows (e2e/README.md): every row 25 px; number columns as wide as their widest
 * text, never cut, 8 px of padding; a name on one line, cut only when its row has no room left. */
async function checkRanking(page: import('@playwright/test').Page, what: string) {
  const m = await page.evaluate(measureRanking, RANK)
  expect(m, `${what}: ranking`).not.toBeNull()
  expect(m!.rows, `${what}: rows`).toBeGreaterThan(0)
  expect(m!.heights, `${what}: row heights`).toEqual([25])
  for (const c of m!.cols) {
    expect(c.cut, `${what}: ${c.head} cut`).toEqual([])
    expect(c.pad, `${what}: ${c.head} padding`).toBe(8)
    expect(c.slack, `${what}: ${c.head} narrower than its text`).toBeGreaterThanOrEqual(0)
    expect(c.slack, `${what}: ${c.head} wider than its text`).toBeLessThanOrEqual(3)
  }
  for (const n of m!.names) {
    expect(n.lines, `${what}: ${n.name} on one line`).toBeLessThanOrEqual(22)
    if (n.cut) expect(n.gap, `${what}: ${n.name} cut with ${n.gap}px left in its row`).toBeLessThanOrEqual(1)
  }
  expect(m!.hscroll, `${what}: ranking scrolls sideways`).toBe(false)
  for (const d of m!.headAlign) expect(Math.abs(d), `${what}: heads aligned with their column`).toBeLessThanOrEqual(0.6)
}

for (const id of [BOSS, BOSS2, DUNGEON]) {
  // The field boss on every size and engine: the smoke test every pull request runs.
  test(`fight ${id}: ranking and skills, short and exact`, { tag: id === BOSS ? '@smoke' : [] }, async ({ page }) => {
    await open(page, { fights: [BOSS, BOSS2, DUNGEON] })
    await show(page, id)
    for (const exact of [false, true]) {
      await setExact(page, exact)
      const what = `${id} ${exact ? 'exact' : 'short'}`
      await checkRanking(page, what)
      await checkSkills(page, what)
      const s = await page.evaluate(sweep)
      s.cut = unknown(s.cut)
      expect(s, what).toMatchObject({ cut: [], wrapped: [], over: [], icons: [], pageOver: 0, outside: [] })
    }
    // One player's skills.
    await page.locator(RANK.who).first().click()
    await settle(page)
    await checkSkills(page, `${id} one player`)
    await setExact(page, false)
  })
}

for (const font of FONTS)
  test(`the ranking and skills hold in ${font.name}`, async ({ page }) => {
    await open(page, { fights: [BOSS], font })
    await show(page, BOSS)
    expect(await page.evaluate(() => document.fonts.check('12px "E2E Mono"')), 'test font loaded').toBe(true)
    for (const exact of [false, true]) {
      await setExact(page, exact)
      await checkRanking(page, `${font.name} ${exact ? 'exact' : 'short'}`)
      await checkSkills(page, `${font.name} ${exact ? 'exact' : 'short'}`)
    }
  })

test('the number cards stay in one row, nothing cut', async ({ page }) => {
  await open(page, { fights: [BOSS] })
  await show(page, BOSS)
  const groups = await page.evaluate(measureCards)
  expect(groups.length, 'card groups').toBeGreaterThan(0)
  for (const g of groups) {
    expect(g.perRow.length, `cards in rows ${g.perRow}`).toBe(1)
    expect(g.clipped).toEqual([])
    expect(g.fit, 'numbers in full exactly where they fit').toEqual([])
  }
  // A desktop window has room for the boss fight's numbers in full (the rates' cards have no such numbers).
  if (groups[0]!.width >= 1200) expect(groups.reduce((n, g) => n + g.whole, 0), 'numbers in full').toBeGreaterThan(0)
})

test('the rates of the hit kinds come from the fight\'s hits, not zero', async ({ page }) => {
  // Fight 3 is one player whose every hit is in its log: 277 strong, 271 rapid and 58 double of 472 hits (the crit card counts the companions' hits too).
  await open(page, { fights: [DUNGEON] })
  await show(page, DUNGEON)
  const card = (label: string) => page.getByText(label, { exact: true }).first().locator('..')
  for (const [label, text] of [
    [L('meter.strongRate'), '58.7%'],
    [L('meter.rapidRate'), '57.4%'],
    [L('meter.doubleRate'), '12.3%'],
  ] as const)
    await expect(card(label), label).toContainText(text)
  // 追擊 = DoubleHit is inferred: the card says so (under the value where there is room, always in its popover).
  await card(L('meter.doubleRate')).click()
  await expect(page.getByText(L('meter.doubleRateNote'))).toBeVisible()
  // Hits on an immune target count as 0-damage hits in every rate; that the game counts them is inferred.
  await page.keyboard.press('Escape')
  await card(L('common.critRate')).click()
  await expect(page.getByText(L('meter.immuneHitsNote')).first()).toBeVisible()
})

test('the replay bar is one row', async ({ page }) => {
  await open(page, { fights: [BOSS] })
  await show(page, BOSS)
  for (const speed of ['×1', '×16']) {
    await page.getByRole('combobox', { name: L('replay.replaySpeed') }).click()
    await page.getByRole('option', { name: speed, exact: true }).click()
    await settle(page)
    const b = await page.evaluate(measureReplayBar)
    expect(b, 'replay bar').not.toBeNull()
    expect(b!.rows, `replay bar rows at ${speed}`).toBe(1)
    expect(b!.over, 'replay bar overflow').toBeLessThanOrEqual(0)
    expect(b!.height, 'replay bar height').toBeLessThanOrEqual(44)
  }
})
