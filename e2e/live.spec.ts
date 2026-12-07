// A fight growing live: a number is never drawn wider than its cell, not even for one frame (9.9萬 to 10.1萬 must
// not be painted once in the old width; lib/columns.ts).
import { BOSS, BOSS2, expect, fixture, open, test } from './lib'

const SPEED = 3

test('numbers never outgrow their cells while the fight grows', async ({ page }) => {
  test.setTimeout(90_000)
  await open(page, { fights: [BOSS], live: BOSS2, speed: SPEED })
  await page.evaluate(() => {
    const r = ((window as unknown as { __paint: object }).__paint = {
      frames: 0,
      cells: 0,
      bad: 0,
      seen: [] as string[],
      states: new Set<string>(),
    })
    const rng = document.createRange()
    const check = () => {
      r.frames++
      const tds = document.querySelectorAll<HTMLElement>('td[data-col]')
      r.cells = Math.max(r.cells, tds.length)
      for (const td of tds) {
        if (!td.offsetParent) continue
        const cs = getComputedStyle(td)
        rng.selectNodeContents(td)
        const d =
          rng.getBoundingClientRect().width -
          (td.getBoundingClientRect().width - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight))
        if (d > 0.01) {
          r.bad++
          if (r.seen.length < 8) r.seen.push(`${td.dataset.col} ${td.textContent!.trim()} +${d.toFixed(2)}`)
          break
        }
      }
      r.states.add([...document.querySelectorAll('td[data-col=dps]')].map((td) => td.textContent).join())
    }
    // A resize observer's callback runs after layout and just before the paint, every frame this probe changes.
    const probe = document.createElement('div')
    probe.style.cssText = 'position:fixed;left:-99px;top:0;height:1px;width:1px'
    document.body.append(probe)
    new ResizeObserver(check).observe(probe)
    let k = 0
    const loop = () => {
      probe.style.width = 1 + (k = 1 - k) + 'px'
      requestAnimationFrame(loop)
    }
    requestAnimationFrame(loop)
  })
  // Until the fight is over and saved.
  const f = fixture(BOSS2)
  await page.waitForTimeout((f.frames[f.frames.length - 1]!.at / SPEED) * 1000 + 2000)
  const r = await page.evaluate(() => {
    const p = (
      window as unknown as {
        __paint: { frames: number; cells: number; bad: number; seen: string[]; states: Set<string> }
      }
    ).__paint
    return { frames: p.frames, cells: p.cells, bad: p.bad, seen: p.seen, states: p.states.size }
  })
  expect(r.cells, 'number cells drawn').toBeGreaterThan(0)
  expect(r.states, 'distinct numbers seen (the fight really grew)').toBeGreaterThan(20)
  expect(r.seen, 'numbers painted wider than their cells').toEqual([])
})
