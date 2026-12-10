// A fight where the game hid a target's hit points: the meter and the analysis say only our own numbers are shown.
import { DUNGEON, expect, open, show, sweep, test, toAnalysis, unknown } from './lib'
import { L } from './text'

test('the note on a fight with hidden hit points, on the meter and in the analysis', async ({ page }) => {
  // The saved fight as the app sends one with hidden hit points: our own character only, marked.
  await page.route(`**/e2e/fixtures/${DUNGEON}.json`, async (route) => {
    const f = await (await route.fetch()).json()
    const mark = (v: { personalOnly: boolean; actors: { kind: string }[] }) => {
      v.personalOnly = true
      v.actors = v.actors.filter((a) => a.kind === 'self')
    }
    for (const fr of f.frames) mark(fr.view)
    f.summary.personalOnly = true
    await route.fulfill({ json: f })
  })
  await open(page, { fights: [DUNGEON] })
  await show(page, DUNGEON)
  const note = page.getByTestId('personal-only')
  await expect(note).toContainText(L('meter.partialData'))
  const s = await page.evaluate(sweep)
  s.cut = unknown(s.cut)
  s.over = unknown(s.over)
  expect(s, 'meter').toMatchObject({ cut: [], wrapped: [], over: [], pageOver: 0, outside: [] })

  await toAnalysis(page)
  await expect(note).toBeVisible()
})
