// The character page on a made-up character (src/dev/character.ts): its gear in two columns with how far each piece
// is enhanced, who it is in between, what it is doing (and the quest it is on) and where; under them the places for
// the runes, and the place for planning equipment, not made yet. On a phone it is one column, nothing wider than the page. A
// change told by the app shows at once. What it carries is the items page (items.spec.ts).
import { expect, expectLongNameWhole, open, test } from './lib'
import { L } from './text'

test('character: gear, who and where, the places not made yet', async ({ page }, info) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]')).toHaveCount(10)
  await expect(page.locator('[data-column=left] [data-slot]').first()).toHaveAttribute('data-name', 'weapon')
  await expect(page.locator('[data-slot][data-name=weapon] [data-enhance]')).toHaveText('+9')
  // Gear icons; a dyed piece's as dyed.
  await expect(page.locator('[data-slot][data-name=weapon] [data-gear-icon]')).toHaveAttribute(
    'src',
    /item\/sample_weapon\.png/,
  )
  await expect(page.locator('[data-slot][data-name=head] [data-gear-icon]')).toHaveAttribute(
    'src',
    /item\/sample_helmet\.dyeff0000ff0{40}\.png/,
  )
  // A dyeable piece whose dye is not told: drawn in grey, and marked so; a dyed one and one not dyeable are not.
  await expect(page.locator('[data-slot][data-name=top] [data-dye-unknown]')).toHaveCount(1)
  await expect(page.locator('[data-slot][data-name=top]')).toHaveAttribute('title', new RegExp(L('character.dyeUnknown').split(/[：:]/)[0]!))
  await expect(page.locator('[data-slot][data-name=head] [data-dye-unknown]')).toHaveCount(0)
  await expect(page.locator('[data-slot][data-name=weapon] [data-dye-unknown]')).toHaveCount(0)
  // Enhanced to +0: no badge.
  await expect(page.locator('[data-slot][data-name=emblem] [data-enhance]')).toHaveCount(0)
  await expect(page.locator('[data-name]').filter({ hasText: '角色甲' })).toHaveCount(1)
  await expect(page.locator('[data-level]')).toHaveText('85')
  await expect(page.locator('[data-job]')).toHaveText('職業 001')
  await expect(page.locator('[data-portrait] img')).toHaveAttribute('src', /job\/sample_job\.png/)
  await expect(page.locator('[data-combat-score]')).toContainText((42367).toLocaleString('en-US'))
  // What it is doing and the quest it is on are not shown: the game tells neither (nothing is guessed).
  await expect(page.locator('[data-activity]')).toHaveCount(0)
  await expect(page.locator('[data-quest]')).toHaveCount(0)
  await expect(page.locator('[data-zone]')).toHaveText('地區甲 002')
  // What it carries is not here; the runes and the equipment plan are places only, with nothing made up in them.
  await expect(page.locator('[data-items]')).toHaveCount(0)
  await expect(page.locator('[data-todo]')).toHaveCount(0)
  // The equipment plan: the two pieces whose runes can go further, the first short of item 2 (5 wanted, 3 held).
  await expect(page.locator('[data-enhance-plan] [data-enhance-row]')).toHaveCount(2)
  await expect(page.locator('[data-enhance-row]').first().locator('[data-step]')).toContainText('+9 → +10')
  await expect(page.locator('[data-enhance-row]').first().locator('[data-step]')).toContainText('3%')
  await expect(page.locator('[data-enhance-row]').first().locator('[data-lacking]')).toContainText(L('character.lacking', { n: 2 }))
  await expect(page.locator('[data-enhance-row]').nth(1).locator('[data-lacking]')).toHaveCount(0)
  // What is held shows in its parts (bag and storages), and the bar says it is an estimate.
  await expect(page.locator('[data-enhance-row]').first().locator('[data-need]').first()).toContainText(L('barter.bag', { n: 3 }))
  await expect(page.locator('[data-enhance-row]').first().locator('[data-need]').first()).toContainText(L('barter.storage', { n: 0 }))
  await expect(page.locator('[data-enhance-row]').first().locator('[data-estimate]')).toContainText(L('character.barEstimate'))
  // The catalyst is optional: the first piece lists it (none held), the second does not, and it is never a shortage.
  await expect(page.locator('[data-enhance-row]').first().locator('[data-catalyst]')).toContainText(
    L('common.countOf', { name: '合金粉', n: 5 }),
  )
  await expect(page.locator('[data-enhance-row]').first().locator('[data-catalyst]')).toContainText(L('character.optionalHeld', { held: '' }).replace(/\P{L}+$/u, ''))
  await expect(page.locator('[data-enhance-row]').nth(1).locator('[data-catalyst]')).toHaveCount(0)
  // The runes: what is set in each worn piece (src/dev/character.ts), the total, and the gems held.
  await expect(page.locator('[data-runes] [data-worn-gear]')).not.toHaveCount(0)
  await expect(page.locator('[data-worn-gear]').first().locator('[data-socket]')).toHaveCount(2)
  await expect(page.locator('[data-worn-gear]').first().locator('[data-socket]').first()).toContainText('樣本寶石甲')
  await expect(page.locator('[data-worn-gear]').first().locator('[data-carved]')).toContainText('樣本符文')
  // Their pictures, a rune's from the runes' own.
  await expect(page.locator('[data-worn-gear]').first().locator('[data-socket] img').first()).toHaveAttribute(
    'src',
    /item\/sample_gem\.png/,
  )
  await expect(page.locator('[data-worn-gear]').first().locator('[data-carved] img')).toHaveAttribute(
    'src',
    /rune\/sample_rune\.png/,
  )
  await expect(page.locator('[data-total]')).toContainText(`${L('character.attack')} +8%`)
  await expect(page.locator('[data-held-row]')).toHaveCount(3)
  await expect(page.locator('[data-held-row]').first()).toContainText(
    L('common.countOf', { name: '樣本寶石甲', n: 3 }),
  )
  await info.attach('character', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })

  // The app tells of a change: shown as it comes.
  await page.evaluate(() => {
    const w = window as unknown as { __fixtureEmit: (n: string, p: unknown) => void }
    w.__fixtureEmit('character', {
      name: '角色甲',
      job: 100005,
      level: 86,
      combatScore: 43000,
      x: null,
      y: null,
      zone: 100001,
      bag: null,
      accountStorage: null,
      characterStorage: null,
      equipment: [],
      equipmentKnown: false,
    })
  })
  await expect(page.locator('[data-level]')).toHaveText('86')
  await expect(page.locator('[data-gear-unknown]')).toBeVisible()
})

test('character: a picture that does not load leaves its mark, not a broken image, and is not asked for again', async ({
  page,
}) => {
  await open(page)
  // Not a picture: the gem's, the rune's, item 2's (a material the equipment plan wants), the job's and the money's.
  const asked: Record<string, number> = {}
  const failing = ['item/sample_gem', 'rune/sample_rune', 'item/sample_top', 'job/sample_job', 'item/sample_coin']
  for (const name of failing) {
    await page.route(`**/__e2e_icon/${name}.png`, (route) => {
      asked[name] = (asked[name] ?? 0) + 1
      return route.fulfill({ contentType: 'image/png', body: 'not a picture' })
    })
  }
  await page.evaluate(() => (location.hash = '#/character'))
  const worn = page.locator('[data-worn-gear]').first()
  // A socket's and the carved rune's own marks stand in; a gem held and a material have none, so nothing does.
  await expect(worn.locator('[data-socket]').first()).toContainText('◆')
  await expect(worn.locator('[data-socket]').first().locator('img')).toHaveCount(0)
  await expect(worn.locator('[data-carved]')).toContainText('✦')
  await expect(worn.locator('[data-carved] img')).toHaveCount(0)
  await expect(page.locator('[data-held-row]').first()).toContainText('樣本寶石甲')
  await expect(page.locator('[data-held-row]').first().locator('img')).toHaveCount(0)
  await expect(page.locator('[data-enhance-row]').first().locator('[data-need]').first().locator('img')).toHaveCount(0)
  // The job's: a figure stands in.
  await expect(page.locator('[data-portrait] img')).toHaveCount(0)
  await expect(page.locator('[data-portrait] svg')).toHaveCount(1)
  // The money's, in the choice of moneys shown: nothing stands in.
  await page.locator('[data-currencies]').click()
  await expect(page.getByRole('dialog').locator('[data-money-choice="99"]')).toContainText('代幣甲')
  await expect(page.getByRole('dialog').locator('[data-money-choice="99"] img')).toHaveCount(0)
  // Each was asked for once, though shown in more than one place (the gem in two sockets and in the bag, the money in
  // the wallet and in the choice).
  expect(asked).toEqual(Object.fromEntries(failing.map((x) => [x, 1])))
})

test('character: one column on a phone', async ({ page }, info) => {
  await page.setViewportSize({ width: 393, height: 852 })
  await open(page)
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]')).toHaveCount(10)
  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)
  // Who it is comes first.
  const profile = await page.locator('[data-profile]').boundingBox()
  const gear = await page.locator('[data-column=left]').boundingBox()
  expect(profile!.y).toBeLessThan(gear!.y)
  await info.attach('character-phone', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })
})

test('character: a viewer sees it as well', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]')).toHaveCount(10)
})

test('character: a gear name too long for its slot is shown whole, in more lines', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-slot]')).toHaveCount(10)
  for (const [width, height] of [
    [393, 852],
    [1280, 800],
  ] as const) {
    await page.setViewportSize({ width, height })
    await expectLongNameWhole(page, '[data-gear-name]', `gear ${width}`)
  }
})

test('character: the wallet, and the choice of moneys shown (from here or from the settings page)', async ({
  page,
}, info) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-money][data-key="99"]')).toContainText((12345).toLocaleString('en-US'))
  // The currency row opens the choice of moneys shown: hidden at once, and back.
  await page.locator('[data-currencies]').click()
  const choice = page.getByRole('dialog').locator('[data-money-choice="99"]')
  await expect(choice).toContainText('代幣甲')
  await expect(choice.locator('img')).toHaveAttribute('src', /item\/sample_coin\.png/)
  await choice.getByRole('switch').click()
  await page.locator('[data-money-choices-close]').click()
  await expect(page.locator('[data-money]')).toHaveCount(0)
  // The settings page holds the same choice (the character's tab).
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: L('common.character') }).click()
  const setting = page.locator('[data-money-choice="99"]').getByRole('switch')
  await expect(setting).toHaveAttribute('aria-checked', 'false')
  await setting.click()
  await page.evaluate(() => (location.hash = '#/character'))
  await expect(page.locator('[data-money][data-key="99"]')).toBeVisible()
  await info.attach('wallet', { body: await page.screenshot({ fullPage: true }), contentType: 'image/png' })
  // A money's name in the choice of moneys shown too long for its place is shown whole.
  await page.locator('[data-currencies]').click()
  await expectLongNameWhole(page, '[data-money-choice] span:not([role])', 'money choice')
})
