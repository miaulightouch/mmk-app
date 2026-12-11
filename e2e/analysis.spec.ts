// The fight analysis page on saved fights: the list of who did what, a player's tabs, the number cards and the hits.
import {
  fixture,
  CALC,
  checkSkills,
  BOSS,
  EFFECTS,
  expect,
  isPhone,
  measureBefore,
  measureCards,
  measurePage,
  measureRanking,
  open,
  pick,
  plotOf,
  players,
  show,
  sweep,
  tab,
  test,
  toAnalysis,
  unknown,
} from './lib'
import { L } from './text'

const ROSTER = { head: [L('common.character')], who: 'td div[h-5] > span' }

async function checkPage(page: import('@playwright/test').Page, what: string) {
  const p = await page.evaluate(measurePage)
  expect(p.over, `${what}: page wider than the window`).toBeLessThanOrEqual(0)
  if (p.tabs) {
    expect(p.tabs.rows, `${what}: tabs in one row`).toBe(1)
    expect(p.tabs.over, `${what}: tabs overflow`).toBeLessThanOrEqual(0)
  }
  for (const t of p.title) expect(t.cut, `${what}: title「${t.text}」cut`).toBe(false)
  const s = await page.evaluate(sweep)
  s.cut = unknown(s.cut)
  s.over = unknown(s.over)
  expect(s, what).toMatchObject({ cut: [], wrapped: [], over: [], icons: [], pageOver: 0, outside: [] })
}

for (const id of [BOSS, EFFECTS]) {
  test(`fight ${id}: the list, a player's tabs, the whole party`, async ({ page }) => {
    await open(page, { fights: [BOSS, EFFECTS] })
    await show(page, id)
    await toAnalysis(page)

    const r = await page.evaluate(measureRanking, ROSTER)
    expect(r, 'list').not.toBeNull()
    expect(r!.heights, 'list row heights').toEqual([25])
    for (const c of r!.cols) {
      expect(c.cut, `list ${c.head} cut`).toEqual([])
      expect(c.pad, `list ${c.head} padding`).toBe(8)
      expect(c.slack, `list ${c.head} narrower than its text`).toBeGreaterThanOrEqual(0)
      expect(c.slack, `list ${c.head} wider than its text`).toBeLessThanOrEqual(3)
    }
    for (const n of r!.names)
      if (n.cut) expect(n.gap, `list: ${n.name} cut with ${n.gap}px left`).toBeLessThanOrEqual(1)
    await checkPage(page, 'list')

    const who = players(id).find((p) => p.hits)!
    await pick(page, who.name)
    // A name picked opens the trend, with the numbers.
    await expect(page.getByRole('tab', { name: L('analysis.trend') })).toHaveAttribute('data-state', 'active')
    const cards = await page.evaluate(measureCards)
    expect(cards.length, 'number cards').toBeGreaterThan(0)
    for (const g of cards) {
      expect(g.clipped, 'number cards cut').toEqual([])
      expect(g.fit, 'numbers in full exactly where they fit').toEqual([])
      // One row where they fit; an upright phone has two rows of three.
      if (g.width < 600) expect(g.perRow, `cards at ${g.width}px`).toEqual([3, 3])
      else expect(g.perRow.length, `cards at ${g.width}px in rows ${g.perRow}`).toBe(1)
    }
    await checkPage(page, 'trend')

    for (const t of [L('common.skill'), L('analysis.timeline')]) {
      await tab(page, t)
      await checkPage(page, t)
      if (t === L('common.skill')) await checkSkills(page, t)
    }
    await tab(page, L('analysis.hitsTab'))
    await checkPage(page, L('analysis.hitsTab'))
    // The biggest hit is picked at first, and what came before it listed.
    await page.locator('main [data-before]').waitFor()
    const before = await page.evaluate(measureBefore)
    expect(before?.rows, '「前 N 秒」rows').toBeGreaterThan(0)
    if (before) {
      expect(before.heights.length, `「前 N 秒」rows of one height: ${before.heights}`).toBe(1)
      expect(before.heights[0]!, '「前 N 秒」one line').toBeLessThanOrEqual(20)
      expect(before.bad, '「前 N 秒」wrapped or cut').toEqual([])
    }

    // A skill row opens its hits.
    await tab(page, L('common.skill'))
    const skill = page.locator('main [role=tabpanel][data-state=active] table tbody tr').first()
    if (await skill.count()) {
      await skill.click()
      await expect(page.getByRole('tab', { name: L('analysis.hitsTab') })).toHaveAttribute('data-state', 'active')
    }

    // On a phone the name in the title opens the list; the one picked there comes back to the tab.
    if (isPhone(page) && (await page.locator('main h2 button[data-change-player]').count())) {
      await tab(page, L('common.skill'))
      await page.locator('main h2 button[data-change-player]').click()
      await expect(page.getByRole('tab', { name: L('analysis.roster') })).toHaveAttribute('data-state', 'active')
      const other = players(id).find((p) => p.id !== who.id) ?? who
      await pick(page, other.name)
      await expect(page.getByRole('tab', { name: L('common.skill') })).toHaveAttribute('data-state', 'active')
    }

    await page.getByRole('button', { name: L('analysis.clearTeam') }).click()
    for (const t of [L('analysis.trend'), L('common.skill')]) {
      await tab(page, t)
      await checkPage(page, `party ${t}`)
    }
  })
}

test(`fight ${EFFECTS}: a shatter lists the hits whose stacks it used, and the charts zoom by touch or wheel, up and down too`, async ({
  page,
}) => {
  await open(page, { fights: [EFFECTS] })
  await show(page, EFFECTS)
  await toAnalysis(page)
  const who = players(EFFECTS).find((p) => p.hits)!
  await pick(page, who.name)
  await tab(page, L('analysis.hitsTab'))
  const f = fixture(EFFECTS)
  const log = f.hits.find((h) => h.who[0] === who.id)!.log
  // The first time the target's 25 stacks go: the hit right after the drop.
  const boom = log.hits.find((h) => Math.abs(h.t - 12.687) < 0.001 && h.amount === 120123)!
  const c = page.locator('main [role=tabpanel][data-state=active] canvas')
  const { at, box: b } = await plotOf(c)
  const p = at(boom.t, boom.amount)
  // This tap has missed now and then on CI (chromium, 375 wide) and never where it can be run again and again: what the
  // canvas received, and where it was then, go on the failure, so the next miss says why.
  await page.evaluate(() => {
    const w = window as unknown as { __taps: string[] }
    w.__taps = []
    const el = document.querySelector('main [role=tabpanel][data-state=active] canvas')!
    for (const type of ['pointerdown', 'pointerup', 'pointercancel'])
      el.addEventListener(type, (e) => {
        const r = el.getBoundingClientRect()
        w.__taps.push(
          `${type} at ${Math.round(performance.now())}ms (${(e as PointerEvent).clientX}, ${(e as PointerEvent).clientY}), canvas at (${r.x}, ${r.y}) ${r.width}×${r.height}`,
        )
      })
  })
  if (isPhone(page)) await page.touchscreen.tap(p.x, p.y)
  else await page.mouse.click(p.x, p.y)
  const used = page.locator('main section', { hasText: L('analysis.consumed') }).first()
  try {
    await expect(used).toContainText(L('analysis.stacksN', { n: 25 }))
  } catch (e) {
    const seen = await page.evaluate(() => (window as unknown as { __taps: string[] }).__taps)
    const box = await c.boundingBox()
    throw new Error(
      `${(e as Error).message}\naimed at (${p.x.toFixed(1)}, ${p.y.toFixed(1)}), canvas measured at (${b.x}, ${b.y}) ${b.width}×${b.height}, now ${JSON.stringify(box)}\nreceived: ${seen.join(' | ') || 'nothing'}`,
      { cause: e },
    )
  }
  await expect(used).toContainText(L('analysis.fromHits', { n: 14 }).replace(/^\P{L}+/u, ''))
  await checkPage(page, 'shatter')

  // Zoom: two fingers apart on a phone, the wheel with a mouse; then the button zooms back out.
  if (isPhone(page))
    await page.evaluate(({ x, y }) => {
      const el = document.querySelector('main [role=tabpanel][data-state=active] canvas')!
      const send = (type: string, id: number, cx: number) =>
        el.dispatchEvent(
          new PointerEvent(type, {
            pointerId: id,
            pointerType: 'touch',
            clientX: cx,
            clientY: y,
            bubbles: true,
            isPrimary: id === 1,
          }),
        )
      send('pointerdown', 1, x - 10)
      send('pointerdown', 2, x + 10)
      for (let d = 15; d <= 100; d += 5) {
        send('pointermove', 1, x - d)
        send('pointermove', 2, x + d)
      }
      send('pointerup', 1, x - 100)
      send('pointerup', 2, x + 100)
    }, p)
  else {
    await page.mouse.move(p.x, p.y)
    for (let i = 0; i < 4; i++) await page.mouse.wheel(0, -100)
  }
  const reset = page.getByRole('button', { name: L('analysis.resetZoom') })
  await expect(reset).toBeVisible()
  await checkPage(page, 'zoomed hits')
  // The damage too: two fingers apart up and down on a phone, the wheel over the value axis with a mouse.
  const before = await c.screenshot()
  if (isPhone(page))
    await page.evaluate(
      ({ x, y }) => {
        const el = document.querySelector('main [role=tabpanel][data-state=active] canvas')!
        const send = (type: string, id: number, cy: number) =>
          el.dispatchEvent(
            new PointerEvent(type, {
              pointerId: id,
              pointerType: 'touch',
              clientX: x,
              clientY: cy,
              bubbles: true,
              isPrimary: id === 1,
            }),
          )
        send('pointerdown', 1, y - 25)
        send('pointerdown', 2, y + 25)
        for (let d = 30; d <= 60; d += 5) {
          send('pointermove', 1, y - d)
          send('pointermove', 2, y + d)
        }
        send('pointerup', 1, y - 60)
        send('pointerup', 2, y + 60)
      },
      { x: b.x + b.width / 2, y: b.y + b.height / 2 },
    )
  else {
    await page.mouse.move(b.x + 20, b.y + b.height - 40)
    for (let i = 0; i < 4; i++) await page.mouse.wheel(0, -100)
  }
  await expect.poll(async () => Buffer.compare(await c.screenshot(), before)).not.toBe(0)
  await checkPage(page, 'hits zoomed up and down')
  // The same stretch on the other time charts; the button zooms all back out, the damage too.
  await tab(page, L('analysis.timeline'))
  await expect(reset).toBeVisible()
  await reset.click()
  await expect(reset).toHaveCount(0)
  await tab(page, L('analysis.hitsTab'))
  await expect(reset).toHaveCount(0)
})

test(`fight ${CALC}: a hit's damage as a receipt, whole, with the tabs still there above a long tab`, async ({
  page,
}) => {
  await open(page, { fights: [CALC] })
  await show(page, CALC)
  await toAnalysis(page)
  const who = players(CALC).find((p) => p.hits)!
  await pick(page, who.name)
  await tab(page, L('analysis.hitsTab'))
  const f = fixture(CALC)
  const log = f.hits.find((h) => h.who[0] === who.id)!.log
  // A shatter with its receipt, setting off stacks (no other dot near it).
  const boom = log.hits.find((h) => Math.abs(h.t - 42.756) < 0.001 && h.amount === 1008425)!
  const { x, y } = (await plotOf(page.locator('main [role=tabpanel][data-state=active] canvas'))).at(
    boom.t,
    boom.amount,
  )
  if (isPhone(page)) await page.touchscreen.tap(x, y)
  else await page.mouse.click(x, y)
  const receipt = page.locator('main section', { hasText: L('analysis.damageBreakdown') })
  await expect(receipt).toContainText(L('analysis.baseDamage'))
  await expect(receipt).toContainText('1,008,425')
  await expect(receipt).toContainText(L('analysis.targetDefenceLabel'))
  // The roll it is held to is the tables' (0.05 in the fixture), worded from them.
  const esc = (x: string) => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  await expect(receipt).toContainText(new RegExp(`${esc(L('analysis.rollNote', { n: '5%' }))}|${esc(L('analysis.beyondRoll', { n: '5%' }))}`))
  await expect(page.locator('main section', { hasText: L('analysis.consumed') }).first()).toContainText(L('analysis.stacksN', { n: 25 }))
  // Each line starts with its icon: the skill's on the base, an effect's (a rune's own for a rune's) on its sources;
  // a source with none keeps the room, so the column stays straight.
  await expect(receipt.locator('img[data-icon=skill]')).toHaveAttribute('src', /\/skill\//)
  const sources = receipt.locator('ol ul > li')
  const icons = receipt.locator('ol ul > li > [data-icon]')
  await expect(icons).toHaveCount(await sources.count())
  await expect(receipt.locator('img[data-icon=source][src*="/rune/"]').first()).toBeVisible()
  await expect(receipt.locator('img[data-icon=source][src*="/buff/"]').first()).toBeVisible()
  // Every line's icon, or the room kept for none, starts at the same x and is as wide as the others.
  const column = async () => {
    const boxes = await icons.evaluateAll((l) =>
      l.map((e) => {
        const r = e.getBoundingClientRect()
        return { x: Math.round(r.x), w: Math.round(r.width) }
      }),
    )
    const xs = boxes.map((b) => b.x)
    const ws = boxes.map((b) => b.w)
    expect(new Set(xs).size, `icon column: ${xs}`).toBe(1)
    expect(new Set(ws).size, `icon widths: ${ws}`).toBe(1)
    expect(ws[0], 'icon width').toBeGreaterThan(0)
  }
  await column()
  // Another hit, one of whose sources has no icon (the measured one): it keeps the room.
  const plain = log.hits.find((h) => Math.abs(h.t - 15.517) < 0.001 && h.amount === 894212)!
  const at = (await plotOf(page.locator('main [role=tabpanel][data-state=active] canvas'))).at(plain.t, plain.amount)
  if (isPhone(page)) await page.touchscreen.tap(at.x, at.y)
  else await page.mouse.click(at.x, at.y)
  await expect(receipt).toContainText('894,212')
  await expect(receipt.locator('i[data-icon=none]').first()).toBeAttached()
  await expect(icons).toHaveCount(await sources.count())
  await column()
  const tabs = (await page.getByRole('tablist').boundingBox())!
  expect(tabs.height, 'tabs squeezed').toBeGreaterThan(20)
  await checkPage(page, 'receipt')
})
