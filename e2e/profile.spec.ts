// Whose game account MMK reads. Known: the status bar names the character whose account's data is kept (never the
// account's number). Not known while the game's traffic is read: the status bar shows nothing but a warning, whole,
// in the warning colour, until it is known. With MMK_SHOTS=<folder>, a picture of the bar either way is kept there.
import { mkdirSync } from 'node:fs'
import { BOSS, expect, open, test } from './lib'
import { L, text } from './text'

/** The warning, whole (it is shown whole, on a second line if need be). */
const WARNING = Object.fromEntries((['zh-TW', 'ja', 'en'] as const).map((l) => [l, text(l, 'status.noCharacterWarning')]))

test('the status bar names the character whose account the data is kept in', async ({ page }) => {
  await open(page, { fights: [BOSS] })
  const bar = page.locator('footer.statusbar')
  await expect(bar.locator('[data-account]')).toHaveText('Tester')
  await expect(page.locator('[data-unidentified]')).toHaveCount(0)
  await expect(bar).toContainText('CPU')
})

for (const [lang, warning] of Object.entries(WARNING)) {
  test(`an account not known: the bar is a warning and nothing else (${lang}) @smoke`, async ({ page }, info) => {
    await page.addInitScript((id) => localStorage.setItem('mmk.lang', JSON.stringify(id)), lang)
    // A viewer keeps its own language (the app's window takes the host's).
    await open(page, { fights: [BOSS], unidentified: true, viewer: true })
    const warn = page.locator('footer[data-unidentified]')
    await expect(warn).toBeVisible()
    await expect(warn).toHaveAttribute('role', 'alert')
    await expect(warn).toContainText(warning)
    // One bar, with none of the usual: no state, latency, CPU, RAM, nor any character.
    await expect(page.locator('footer.statusbar')).toHaveCount(1)
    for (const s of ['CPU', 'RAM']) await expect(warn).not.toContainText(s)
    await expect(page.locator('[data-account]')).toHaveCount(0)
    // Read whole: nothing cut off, on a phone too.
    const cut = await warn.evaluate((f) =>
      [...f.querySelectorAll('span')].some((s) => s.scrollWidth > s.clientWidth + 1),
    )
    expect(cut, 'warning cut off').toBe(false)
    const box = (await warn.boundingBox())!
    expect(box.x + box.width).toBeLessThanOrEqual(page.viewportSize()!.width + 0.5)
    // The theme's warning colour (the palette's yellow), not the panel's.
    // Compared as painted (WebKit tells a colour mixed by UnoCSS in oklab).
    const colors = await warn.evaluate((f) => {
      const ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true })!
      const rgb = (c: string) => {
        ctx.clearRect(0, 0, 1, 1)
        ctx.fillStyle = c
        ctx.fillRect(0, 0, 1, 1)
        return [...ctx.getImageData(0, 0, 1, 1).data]
      }
      const want = getComputedStyle(document.documentElement).getPropertyValue('--colors-warn').trim()
      return { got: rgb(getComputedStyle(f).backgroundColor), want: rgb(want), named: want }
    })
    expect(colors.named, '--colors-warn').not.toBe('')
    colors.got.forEach((v, i) =>
      expect(Math.abs(v - colors.want[i]!), `${colors.got} vs ${colors.want}`).toBeLessThanOrEqual(2),
    )
    const dir = process.env.MMK_SHOTS
    if (dir) {
      mkdirSync(dir, { recursive: true })
      await page.screenshot({ path: `${dir}/unidentified-${lang}-${info.project.name}.png` })
    }
  })
}

test('the warning goes once the account is known', async ({ page }, info) => {
  await open(page, { fights: [BOSS], unidentified: true })
  await expect(page.locator('[data-unidentified]')).toBeVisible()
  await page.evaluate(() => {
    const emit = (window as unknown as { __fixtureEmit: (n: string, p: unknown) => void }).__fixtureEmit
    const s = {
      state: 'idle',
      source: 'fixture',
      error: null,
      packets: 0,
      frames: 0,
      messages: 0,
      flows: 1,
      dropped: 0,
      gaps: 0,
    }
    emit('status', {
      ...s,
      latencyAvgMs: 0.04,
      latencyMaxMs: 0.2,
      inCombat: false,
      usage: null,
      unidentified: false,
      profile: { known: true, name: 'Tester' },
    })
  })
  await expect(page.locator('[data-unidentified]')).toHaveCount(0)
  await expect(page.locator('footer.statusbar [data-account]')).toHaveText('Tester')
  const dir = process.env.MMK_SHOTS
  if (dir) {
    mkdirSync(dir, { recursive: true })
    await page.screenshot({ path: `${dir}/known-${info.project.name}.png` })
  }
})

test('a capture problem is shown in the bar, with its reason', async ({ page }) => {
  await open(page, { fights: [BOSS], warn: true })
  const warn = page.locator('footer.statusbar [data-warning]')
  await expect(warn).toHaveCount(1)
  await expect(warn).toContainText('disk full')
  // The usual bar stays: the capture goes on.
  await expect(page.locator('footer.statusbar')).toContainText('CPU')
})

// Kept files found not to read before the window was open are asked for when it starts (lib/events.ts): no event
// of them reached the page, and they are still shown.
test('a kept file found not to read before the window opened is shown in the bar', async ({ page }) => {
  await page.addInitScript(() => {
    ;(window as unknown as { __fixtureProblems: unknown[] }).__fixtureProblems = [
      { where: 'kept:config.json', message: { key: 'err.kept.setAside', params: { file: 'config.json', aside: 'config.json.bad' } } },
    ]
  })
  await open(page, { fights: [BOSS] })
  await expect(page.locator('[data-problem]')).toContainText(L('err.kept.setAside', { file: 'config.json', aside: 'config.json.bad' }))
})

// The same for a problem the backend told and that is not over (here: progress.json not written): asked for with the
// kept files when the window starts (it may have been closed to the tray meanwhile).
test('a problem told before the window opened, and not over, is shown in the bar', async ({ page }) => {
  await page.addInitScript(() => {
    ;(window as unknown as { __fixtureProblems: unknown[] }).__fixtureProblems = [
      { where: 'err.progress.unwritable', message: { key: 'err.progress.unwritable' } },
    ]
  })
  await open(page, { fights: [BOSS] })
  await expect(page.locator('[data-problem]')).toContainText(L('err.progress.unwritable'))
})

test('kinds of message moved by a game update are shown in the bar, with how many', async ({ page }) => {
  await open(page, { fights: [BOSS], drift: true })
  const warn = page.locator('footer.statusbar [data-warning]')
  await expect(warn).toHaveCount(1)
  // The count the core gave, in the words of the language shown (zh-TW by default).
  await expect(warn).toContainText('2')
  await expect(warn).toContainText('MMK')
})

// The game data's rows whose opening times were not read are told: in the bar, in the warning colour, and their
// tables and counts in the details. None: nothing of it.
test('the status bar tells of game data rows whose opening times were not read', async ({ page }) => {
  await open(page, { fights: [BOSS], unreadStart: true })
  const bar = page.locator('footer.statusbar')
  const mark = bar.locator('[data-unread-start]')
  await expect(mark).toBeVisible()
  await expect(mark).toHaveClass(/text-warn/)
  await bar.click()
  // By kind, in the UI's words; a kind this build has no words for counts as "other".
  await expect(page.locator('.pop')).toContainText(
    [
      L('common.countOf', { name: L('status.unreadKind.abyssSchedule'), n: 1 }),
      L('common.countOf', { name: L('status.unreadKind.shopProduct'), n: 2 }),
      L('common.countOf', { name: L('status.unreadKind.other'), n: 3 }),
    ].join(L('common.listSeparator')),
  )
})

// The core started over after faults of its own (CoreReset): how many times, in the bar in the warning colour and
// in the details. None: nothing of it.
test('the status bar tells how many times the core started over', async ({ page }) => {
  await open(page, { fights: [BOSS], coreResets: true })
  const bar = page.locator('footer.statusbar')
  const mark = bar.locator('[data-core-resets]')
  await expect(mark).toBeVisible()
  await expect(mark).toHaveClass(/text-warn/)
  await expect(mark).toContainText(L('status.coreResets', { n: 2 }))
  await bar.click()
  await expect(page.locator('.pop')).toContainText(L('status.coreResetsTip', { n: 2 }))
})

test('no word of core restarts when the core never started over', async ({ page }) => {
  await open(page, { fights: [BOSS] })
  await expect(page.locator('footer.statusbar')).toBeVisible()
  await expect(page.locator('[data-core-resets]')).toHaveCount(0)
})

test('no word of unread rows when every opening time was read', async ({ page }) => {
  await open(page, { fights: [BOSS] })
  await expect(page.locator('footer.statusbar')).toBeVisible()
  await expect(page.locator('[data-unread-start]')).toHaveCount(0)
})
