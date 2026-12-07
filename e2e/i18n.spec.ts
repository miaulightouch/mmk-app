// The UI in each language: chosen by the browser's language, or by hand on the viewer's settings page; kept on the
// device. The game's own names are not translated (they are the fixture's). With MMK_SHOTS=<folder>, a picture of
// each page in each language is kept there (for a look at how long texts fit).
import { mkdirSync } from 'node:fs'
import { EFFECTS, expect, open, show, test } from './lib'

const LANGS = [
  { id: 'ja', nav: ['ダメージメーター', '戦闘分析', 'デイリー／ウィークリー'], settings: '設定' },
  { id: 'en', nav: ['Damage meter', 'Combat analysis', 'Daily / Weekly'], settings: 'Settings' },
] as const
const PAGES = ['', '#/analysis', '#/progress', '#/settings']

for (const l of LANGS) {
  test(`shows ${l.id} when chosen @smoke`, async ({ page }) => {
    await page.addInitScript((id) => localStorage.setItem('mmk.lang', JSON.stringify(id)), l.id)
    await open(page, { fights: [EFFECTS], viewer: true })
    await expect(page.locator('html')).toHaveAttribute('lang', l.id)
    // Phones keep the menu in a drawer.
    if ((page.viewportSize()?.width ?? 0) < 900) await page.getByRole('button', { name: /^(メニュー|Menu)$/ }).click()
    for (const n of l.nav) await expect(page.getByRole('link', { name: n })).toBeVisible()
    // Nothing left in the source language (kanji are Japanese's own: English only).
    if (l.id === 'en') expect(await page.evaluate(() => document.body.innerText)).not.toMatch(/[\u4e00-\u9fff]/)
  })

  test(`pictures of every page in ${l.id}`, async ({ page }, info) => {
    const dir = process.env.MMK_SHOTS
    test.skip(!dir, 'MMK_SHOTS names the folder')
    mkdirSync(dir!, { recursive: true })
    await page.addInitScript((id) => localStorage.setItem('mmk.lang', JSON.stringify(id)), l.id)
    await open(page, { fights: [EFFECTS], viewer: true })
    await show(page, EFFECTS)
    for (const p of PAGES) {
      await page.evaluate((h) => (location.hash = h), p)
      await page.waitForTimeout(600)
      await page.screenshot({ path: `${dir}/${l.id}-${info.project.name}-${p.replace(/\W/g, '') || 'meter'}.png` })
    }
  })
}

test('the browser’s language is followed until one is chosen', async ({ browser }) => {
  for (const [locale, word] of [
    ['ja-JP', 'ダメージメーター'],
    ['en-US', 'Damage meter'],
    ['zh-TW', '傷害統計'],
  ] as const) {
    const ctx = await browser.newContext({ locale, viewport: { width: 1280, height: 800 } })
    const page = await ctx.newPage()
    await open(page, { fights: [EFFECTS], viewer: true })
    await expect(page.getByRole('link', { name: word })).toBeVisible()
    await ctx.close()
  }
})

test('a viewer picks its language on its settings page, and keeps it', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('combobox', { name: '語言' }).click()
  await page.getByRole('option', { name: 'English' }).click()
  await expect(page.getByRole('heading', { name: 'Display' })).toBeVisible()
  expect(await page.evaluate(() => localStorage.getItem('mmk.lang'))).toBe('"en"')
  await page.reload()
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('heading', { name: 'Display' })).toBeVisible()
})

test('numbers are in 萬／億 in Chinese and Japanese, K／M／B in English, until units are chosen', async ({ page }) => {
  for (const [id, has, hasNot] of [
    ['en', /\d[KMB]\b/, /[萬万億]/],
    ['ja', /[万億]/, /\d[KMB]\b/],
  ] as const) {
    await page.addInitScript((v) => localStorage.setItem('mmk.lang', JSON.stringify(v)), id)
    await open(page, { fights: [EFFECTS], viewer: true })
    await show(page, EFFECTS)
    const text = await page.locator('main').first().innerText()
    expect(text, id).toMatch(has)
    expect(text, id).not.toMatch(hasNot)
    await page.evaluate(() => localStorage.clear())
  }
})
