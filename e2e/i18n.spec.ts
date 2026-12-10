// The UI in each language: chosen by the browser's language, or by hand on the viewer's settings page; kept on the
// device. The game's own names are not translated (they are the fixture's). With MMK_SHOTS=<folder>, a picture of
// each page in each language is kept there (for a look at how long texts fit).
import { mkdirSync } from 'node:fs'
import zhTW from '../src/locales/zh-TW'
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
  // The side menu's (a wide window) comes first; this page's is the last.
  await page.getByRole('combobox', { name: '語言' }).last().click()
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

test('“follow game version” shows 正體中文 for TW and Japanese for JP, and moves when the host changes service', async ({
  browser,
}) => {
  const ctx = await browser.newContext({ locale: 'en-US', viewport: { width: 1280, height: 800 } })
  const page = await ctx.newPage()
  await page.addInitScript(() => localStorage.setItem('mmk.lang', JSON.stringify('region')))
  await open(page, { fights: [EFFECTS], viewer: true, region: 'jp' })
  await expect(page.getByRole('link', { name: 'ダメージメーター' })).toBeVisible()
  await expect(page.locator('html')).toHaveAttribute('lang', 'ja')
  // The host started again on the other service: the page follows, no reload.
  await page.evaluate(() =>
    (window as unknown as { __fixtureEmit: (n: string, p: unknown) => void }).__fixtureEmit('region', { active: 'tw' }),
  )
  await expect(page.getByRole('link', { name: '傷害統計' })).toBeVisible()
  await expect(page.locator('html')).toHaveAttribute('lang', 'zh-Hant-TW')
  await ctx.close()
})

test('a viewer can choose “follow game version” on its settings page, and keeps it', async ({ page }) => {
  await open(page, { viewer: true, region: 'jp' })
  await page.evaluate(() => (location.hash = '#/settings'))
  // The side menu's (a wide window) comes first; this page's is the last.
  await page.getByRole('combobox', { name: '語言' }).last().click()
  await page.getByRole('option', { name: '自動（遊戲版本）' }).click()
  await expect(page.locator('html')).toHaveAttribute('lang', 'ja')
  expect(await page.evaluate(() => localStorage.getItem('mmk.lang'))).toBe('"region"')
})

test('the side menu offers the language too, and it is the same value as on the settings page', async ({ page }) => {
  await open(page, { fights: [EFFECTS], viewer: true })
  // A phone keeps the menu in a drawer; a wide window shows its column (icons only: the language is its globe).
  if ((page.viewportSize()?.width ?? 0) < 900) await page.getByRole('button', { name: '選單' }).click()
  await page.getByRole('combobox', { name: '語言' }).click()
  await page.getByRole('option', { name: 'English' }).click()
  await expect(page.locator('html')).toHaveAttribute('lang', 'en')
  expect(await page.evaluate(() => localStorage.getItem('mmk.lang'))).toBe('"en"')
  // The settings page shows the same choice.
  await page.evaluate(() => (location.hash = '#/settings'))
  await expect(page.getByRole('heading', { name: 'Display' })).toBeVisible()
  await expect(page.getByRole('combobox', { name: 'Language' }).last()).toContainText('English')
})

test('in the app’s window the side menu sets the app’s language, and saving the settings keeps it', async ({
  page,
}) => {
  test.skip((page.viewportSize()?.width ?? 0) < 900, 'phones are always viewers')
  await open(page, { fights: [EFFECTS] })
  await page.getByRole('combobox', { name: '語言' }).click()
  await page.getByRole('option', { name: '日本語' }).click()
  await expect(page.locator('html')).toHaveAttribute('lang', 'ja')
  await page.evaluate(() => (location.hash = '#/settings'))
  await page.getByRole('tab', { name: '表示', exact: true }).click()
  await expect(page.getByRole('combobox', { name: '言語' }).last()).toContainText('日本語')
  // Saving the form (opened before or after) does not bring back an older choice.
  await page.getByRole('button', { name: '保存', exact: true }).click()
  await expect(page.locator('html')).toHaveAttribute('lang', 'ja')
})

test('the language menu shows its choice whole (nothing cut short with …) in every language, here and in the side menu', async ({
  browser,
}, info) => {
  const { width, height } = info.project.use.viewport!
  const cases = [
    { locale: 'zh-TW', pref: 'auto', region: 'tw' },
    { locale: 'ja-JP', pref: 'auto', region: 'tw' },
    { locale: 'en-US', pref: 'auto', region: 'tw' },
    { locale: 'en-US', pref: 'region', region: 'tw' },
    { locale: 'en-US', pref: 'region', region: 'jp' },
  ] as const
  for (const c of cases) {
    const ctx = await browser.newContext({ ...info.project.use, locale: c.locale, viewport: { width, height } })
    const page = await ctx.newPage()
    await page.addInitScript((p) => localStorage.setItem('mmk.lang', JSON.stringify(p)), c.pref)
    await open(page, { viewer: true, region: c.region })
    await page.evaluate(() => (location.hash = '#/settings'))
    if (width < 900)
      await page
        .getByRole('button', { name: /^(選單|メニュー|Menu)$/ })
        .click()
        .catch(() => {})
    // Every visible language menu: its text must fit its field.
    const cut = await page.evaluate(() =>
      [...document.querySelectorAll<HTMLElement>('button[role="combobox"]')]
        .filter((b) => b.offsetWidth > 60 && /語言|言語|Language/.test(b.getAttribute('aria-label') ?? ''))
        .map((b) => {
          const s = [...b.querySelectorAll<HTMLElement>('span')].find((x) => x.scrollWidth > 0)
          return { text: b.textContent, cut: !!s && s.scrollWidth > s.clientWidth }
        })
        .filter((x) => x.cut),
    )
    expect(cut, JSON.stringify(c)).toEqual([])
    await ctx.close()
  }
})

test('no page shows a key where its text should be, in any language', async ({ page }) => {
  test.setTimeout(180_000)
  const keys = Object.keys(zhTW)
  const ROUTES = [
    '',
    '#/analysis',
    '#/character',
    '#/items',
    '#/progress',
    '#/quests',
    '#/shops',
    '#/altering',
    '#/guild-chat',
    '#/settings',
    '#/host-settings',
  ]
  await open(page, { fights: [EFFECTS], viewer: true })
  await show(page, EFFECTS)
  for (const lang of ['zh-TW', 'ja', 'en']) {
    await page.evaluate((id) => localStorage.setItem('mmk.lang', JSON.stringify(id)), lang)
    await page.reload()
    for (const r of ROUTES) {
      await page.evaluate((h) => (location.hash = h), r)
      // The router changes its route only once the page's code is loaded: then the page read below is the one asked
      // for, and no import is in flight when the next language reloads. (A fixed 250 ms wait failed on WebKit with
      // "Importing a module script failed"; that an import cut off by the reload is the cause is my inference: WebKit
      // was not available to reproduce it.)
      await page.waitForFunction((h) => {
        const app = (
          document.querySelector('#app') as {
            __vue_app__?: {
              config: { globalProperties: { $router?: { currentRoute: { value: { fullPath: string } } } } }
            }
          } | null
        )?.__vue_app__
        const router = app?.config.globalProperties.$router
        return !!router && `#${router.currentRoute.value.fullPath}` === (h || '#/')
      }, r)
      // What a person can read: text, and the attributes that carry words.
      const seen = await page.evaluate((ks) => {
        const known = new Set(ks)
        const out: string[] = []
        const check = (v: string | null | undefined, where: string) => {
          if (!v) return
          for (const w of v.split(/[\s,，、:：()（）]+/)) if (known.has(w)) out.push(`${where}: ${w}`)
        }
        for (const el of document.querySelectorAll('*')) {
          for (const a of ['title', 'aria-label', 'placeholder', 'alt', 'value'] as const) check(el.getAttribute(a), a)
          for (const n of el.childNodes) if (n.nodeType === 3) check(n.textContent, 'text')
        }
        return out
      }, keys)
      expect(seen, `${lang} ${r || '#/'}`).toEqual([])
    }
  }
})
