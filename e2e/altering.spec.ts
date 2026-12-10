// The altering page on made-up queues (src/dev/progress.ts): the facilities making something, each work with its ring,
// percent and time left (counting down for the one being made, its own length for one waiting); the facility's time
// left in all; the idle ones named in one line.
import { expect, open, test } from './lib'
import { L, pattern } from './text'

test('altering: each work with how far it is and the time it has left', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/altering'))

  const facilities = page.locator('[data-facility]')
  // All six facilities, in the game's order; those making nothing as an empty card (no count, no time left).
  await expect(facilities).toHaveCount(6)
  const busy = page.locator('[data-facility]:not([data-idle])')
  await expect(busy).toHaveCount(3)
  const metal = facilities.first()
  await expect(metal.locator('[data-work]')).toHaveCount(3)
  // One done (its result to take), one half made, one not started.
  await expect(metal.locator('[data-work][data-done]')).toHaveCount(1)
  await expect(metal.locator('[data-done] [data-left]')).toHaveText(L('altering.ready'))
  await expect(metal.locator('[data-percent]')).toHaveText(['100%', '50%', '0%'])
  await expect(metal.locator('[data-total]')).toContainText(pattern('altering.allDoneIn', {}, '2:59:\\d\\d'))
  // Leather as a recording told it: three done, the fourth at 45%, two waiting.
  const leather = facilities.nth(3)
  await expect(leather.locator('[data-percent]')).toHaveText(['100%', '100%', '100%', '45%', '0%', '0%'])
  await expect(leather.locator('[data-total]')).toContainText(pattern('altering.allDoneIn', {}, '10:53:\\d\\d'))
  const idle = page.locator('[data-facility][data-idle]')
  await expect(idle.locator('header b')).toHaveText([L('altering.clothProcessing'), L('altering.medicineProcessing'), L('altering.ingredientProcessing')])
  // Each facility's own icon before its name, as the game data names it; none where it names none (food).
  await expect(facilities.locator('header b')).toHaveText([
    L('altering.metalProcessing'),
    L('altering.woodProcessing'),
    L('altering.clothProcessing'),
    L('altering.leatherProcessing'),
    L('altering.medicineProcessing'),
    L('altering.ingredientProcessing'),
  ])
  const icons = await facilities.evaluateAll((fs) =>
    fs.map((f) => {
      const i = f.querySelector<HTMLImageElement>('header [data-facility-icon]')
      return i && i.nextElementSibling?.tagName === 'B' ? new URL(i.src).pathname.split('/').slice(-2).join('/') : ''
    }),
  )
  expect(icons).toEqual([
    'facility/facility_altering_metal.png',
    'facility/facility_altering_wood.png',
    'facility/facility_altering_fabric.png',
    'facility/facility_altering_cloth.png',
    'facility/facility_altering_herb.png',
    '',
  ])
  await expect(idle).toContainText([L('altering.empty'), L('altering.empty'), L('altering.empty')])
  await expect(idle.locator('[data-count], [data-total], [data-work]')).toHaveCount(0)

  // Only the work being made counts down; the one waiting its turn shows its own length (2 h, not counting the hour
  // left of the one before it) and stays put; the facility's time left in all counts down too.
  await expect(metal.locator('[data-left][data-making]')).toHaveCount(1)
  const left = metal.locator('[data-work]').nth(1).locator('[data-left]')
  await expect(left).toHaveAttribute('data-making')
  await expect(left).toHaveText(/^0:59:\d\d$/)
  const waiting = metal.locator('[data-work]').nth(2).locator('[data-left]')
  await expect(waiting).toHaveText('2:00:00')
  await expect(leather.locator('[data-left]')).toHaveText([
    L('altering.ready'),
    L('altering.ready'),
    L('altering.ready'),
    /^3:2[78]:\d\d$/,
    '6:20:00',
    '1:05:00',
  ])
  const before = await left.innerText()
  const total = metal.locator('[data-total]')
  const totalBefore = await total.innerText()
  await expect(left).not.toHaveText(before, { timeout: 3000 })
  await expect(total).not.toHaveText(totalBefore, { timeout: 3000 })
  await expect(waiting).toHaveText('2:00:00')

  // Wood holds the most a queue can (7, at level 6): one being made, six waiting, one of them the longest time shown.
  const wood = facilities.nth(1)
  await expect(wood.locator('[data-percent]')).toHaveText(['27%', '0%', '0%', '0%', '0%', '0%', '0%'])
  await expect(wood.locator('[data-left]')).toHaveText([
    /^0:4[23]:\d\d$/,
    '10:53:53',
    '0:30:00',
    '0:30:00',
    '0:30:00',
    '0:30:00',
    '0:30:00',
  ])

  // Seven works to a row from sm (640 px) up; on phones six (today's most a queue holds) to a row, a seventh (level 6)
  // going on below from the left, each ring at least 50 px (52 at 375 and 393). Everywhere the ring inside its column, the percent and the time left
  // whole (not cut off), and no facility wider than its card.
  const rows = (f: typeof wood) =>
    f.locator('[data-work]').evaluateAll((ws) => {
      const by = new Map<number, number[]>()
      for (const w of ws) {
        const r = w.getBoundingClientRect()
        by.set(Math.round(r.top), [...(by.get(Math.round(r.top)) ?? []), Math.round(r.left)])
      }
      return [...by.entries()].sort((a, b) => a[0] - b[0]).map(([, lefts]) => lefts)
    })
  const phone = page.viewportSize()!.width < 640
  const woodRows = await rows(wood)
  const leatherRows = await rows(leather)
  expect(
    woodRows.map((r) => r.length),
    'wood works to a row',
  ).toEqual(phone ? [6, 1] : [7])
  expect(
    leatherRows.map((r) => r.length),
    'leather works to a row',
  ).toEqual([6])
  if (phone) {
    expect(woodRows[1]![0], 'second row from the left').toBe(woodRows[0]![0])
    const rings = await wood
      .locator('[data-work]')
      .evaluateAll((ws) => ws.map((w) => w.firstElementChild!.getBoundingClientRect().width))
    expect(Math.min(...rings), 'ring size on a phone').toBeGreaterThanOrEqual(50)
  }
  const cut = await page
    .locator('[data-left], [data-percent]')
    .evaluateAll((ls) => ls.filter((l) => l.scrollWidth > l.clientWidth).map((l) => l.textContent))
  expect(cut, 'time left or percent cut off').toEqual([])
  const over = await page.locator('[data-work]').evaluateAll((ws) =>
    ws
      .map((w) => {
        const li = w.getBoundingClientRect()
        const ring = w.firstElementChild!.getBoundingClientRect()
        return ring.left < li.left - 0.5 || ring.right > li.right + 0.5 ? w.textContent : ''
      })
      .filter(Boolean),
  )
  expect(over, 'ring wider than its column').toEqual([])
  const wideCards = await facilities.evaluateAll((fs) => fs.filter((f) => f.scrollWidth > f.clientWidth).length)
  expect(wideCards, 'facility wider than its card').toBe(0)

  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)

  // Each facility's header: its name on the left; on the right the time left in all, then a gap, then the works done
  // of all at the far right; all on one line, none of it cut off or wider than the card.
  await expect(busy.locator('[data-count]')).toHaveText(['1/3', '0/7', '3/6'])
  const heads = await busy.locator('header').evaluateAll((hs) =>
    hs.map((h) => {
      const box = (s: string) => h.querySelector(s)!.getBoundingClientRect()
      const [name, total, count] = [box('b'), box('[data-total]'), box('[data-count]')]
      const inner = h.getBoundingClientRect().right - parseFloat(getComputedStyle(h).paddingRight)
      const mid = (r: DOMRect) => r.top + r.height / 2
      return {
        last: h.lastElementChild!.hasAttribute('data-count'),
        atRight: Math.abs(count.right - inner) < 1,
        gap: count.left - total.right,
        afterName: total.left >= name.right,
        oneLine: Math.max(mid(name), mid(total), mid(count)) - Math.min(mid(name), mid(total), mid(count)) < 2,
        wide: h.scrollWidth > h.clientWidth,
        cut: [...h.querySelectorAll('[data-total], [data-count]')].some((e) => e.scrollWidth > e.clientWidth),
      }
    }),
  )
  for (const h of heads) {
    expect(h, 'header laid out').toMatchObject({ last: true, atRight: true, afterName: true, oneLine: true })
    expect(h, 'header whole').toMatchObject({ wide: false, cut: false })
    expect(h.gap, 'gap before the count').toBeGreaterThanOrEqual(12)
  }

  // A character with none told yet.
  await page.getByRole('button', { name: '小號' }).click()
  await expect(page.locator('[data-empty]')).toContainText(L('altering.noData'))
})

test('altering: a long name takes two lines on a phone, shared evenly, the works of a row level', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/altering'))
  // Leather: six works in a row, their names of 3, 6, 7, 3, 11 and 3 characters.
  const leather = page.locator('[data-facility]').nth(3)
  await expect(leather.locator('[data-work]')).toHaveCount(6)
  await expect(leather.locator('[data-name]')).toHaveText([
    '皮革甲',
    '特級皮革甲+',
    '稀有合成孢子乙',
    '皮革甲',
    '特級精煉礦石合金甲乙丙',
    '木板甲',
  ])
  const phone = page.viewportSize()!.width < 640
  const names = await leather.locator('[data-work]').evaluateAll((ws) =>
    ws.map((w) => {
      const n = w.querySelector<HTMLElement>('[data-name]')!
      const r = document.createRange()
      r.selectNodeContents(n)
      // Each line the text makes (the ones the clamp hides too): its width.
      const lines = new Map<number, number>()
      for (const q of r.getClientRects()) lines.set(Math.round(q.top), (lines.get(Math.round(q.top)) ?? 0) + q.width)
      const box = n.getBoundingClientRect()
      return {
        text: n.textContent,
        top: Math.round(box.top),
        height: Math.round(box.height),
        lines: [...lines.entries()].sort((a, b) => a[0] - b[0]).map(([, width]) => width),
        cut: n.scrollHeight > n.clientHeight + 1 || n.scrollWidth > n.clientWidth + 1,
        percentTop: Math.round(w.querySelector('[data-percent]')!.getBoundingClientRect().top),
        leftTop: Math.round(w.querySelector('[data-left]')!.getBoundingClientRect().top),
        over: w.scrollWidth > w.clientWidth,
      }
    }),
  )
  // Whatever the screen: each work whole in its column, the rings, percents and times of the row at one height.
  expect(
    names.map((n) => n.over),
    'work wider than its column',
  ).toEqual(names.map(() => false))
  // A name is never cut: the one too long for two lines (the fifth) takes more, and its card grows; the others keep two
  // lines of height, and the times of their works sit level.
  const LONG = 4
  const rest = names.filter((_, i) => i !== LONG)
  expect(new Set(names.map((n) => n.percentTop)).size, 'percents level').toBe(1)
  expect(new Set(rest.map((n) => n.leftTop)).size, 'times level').toBe(1)
  expect(new Set(names.map((n) => n.top)).size, 'names level').toBe(1)
  expect(new Set(rest.map((n) => n.height)).size, 'names alike in height').toBe(1)
  expect(names[0]!.height, 'two lines of height').toBe(32)
  expect(
    names.map((n) => n.cut),
    'no name cut',
  ).toEqual(names.map(() => false))
  expect(names[LONG]!.height, 'the long name has the room it needs').toBeGreaterThanOrEqual(32)
  expect(names.map((n) => n.lines.length).filter((_, i) => [0, 3, 5].includes(i))).toEqual([1, 1, 1])
  // The others in two lines at most, the characters shared evenly (the lines differ by no more than one character,
  // 12 px, and a little).
  for (const n of rest) {
    expect(n.lines.length, `${n.text} in two lines at most`).toBeLessThanOrEqual(2)
    if (n.lines.length === 2) {
      expect(Math.abs(n.lines[0]! - n.lines[1]!), `${n.text} shared evenly`).toBeLessThanOrEqual(13)
    }
  }
  if (phone) {
    expect(names.map((n) => n.lines.length).slice(0, 4), 'long names in two lines on a phone').toEqual([1, 2, 2, 1])
    expect(names[LONG]!.lines.length, 'the longest name in more lines, all shown').toBeGreaterThanOrEqual(3)
  }
})
