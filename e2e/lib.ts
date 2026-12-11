// What every e2e test shares: opening the UI on saved fights (src/dev/fixture.ts), getting about it, and the
// measurements behind the layout rules (the rules themselves: e2e/README.md).
import { readFileSync } from 'node:fs'
import { deflateSync } from 'node:zlib'
import { test as base, expect, type Locator, type Page } from '@playwright/test'
import type { Fixture } from '../src/dev/fixture'
import { timeAxis, valueAxis } from '../src/lib/chart/view'
import { L } from './text'

/** Fights the tests use (e2e/fixtures/<id>.json): field boss (38–39 players), dungeon parties, one with status effects,
 * one whose hits are worked out (recorded with the attack power and skill grades that needs). */
export const BOSS = 102
export const BOSS2 = 106
export const DUNGEON = 3
export const EFFECTS = 123
export const PARTY = 90
export const CALC = 200

export function fixture(id: number): Fixture {
  return JSON.parse(readFileSync(new URL(`./fixtures/${id}.json`, import.meta.url), 'utf8'))
}

/** Monospace fonts other than the one the page asks for (e2e/fonts/, loaded by the page, so every machine has the
 * same ones): the iPhone's is none of these, so number columns must hold in any of them, whatever width their digits
 * have. The last has fractional letter spacing, which no measuring by whole characters gets right. */
export const FONTS = [
  { name: 'DejaVu Sans Mono', file: 'DejaVuSansMono.ttf' },
  { name: 'Liberation Mono', file: 'LiberationMono-Regular.ttf' },
  { name: 'FreeMono', file: 'FreeMono.ttf' },
  { name: 'DejaVu Sans Mono, letters 0.37 px apart', file: 'DejaVuSansMono.ttf', spacing: '0.37px' },
] as const
export type Font = (typeof FONTS)[number]

/** Problems found and not yet fixed: each is let through, and noted on the test's report, until its fix lands
 * (then take it out here, or the test that finds it again fails). */
export const KNOWN: { match: RegExp; why: string }[] = []

/** `found` less the known problems, which are noted on the report. */
export function unknown(found: string[]) {
  return found.filter((f) => {
    const k = KNOWN.find((x) => x.match.test(f))
    if (k) base.info().annotations.push({ type: 'known issue', description: `${k.why} (${f})` })
    return !k
  })
}

/** Skill names whole unless their cap is reached or the damage bar beside them has no room to give (the meter's
 * skill table, and the analysis page's skills tab). */
export async function checkSkills(page: Page, what: string) {
  const d = await page.evaluate(measureDetail)
  expect(d, `${what}: skill table`).not.toBeNull()
  expect(d!.heights, `${what}: skill rows`).toEqual([25])
  const cut = d!.rows
    .filter((r) => r.cut && r.spare >= 4 && !(r.cap !== null && r.width >= r.cap - 1))
    .map(
      (r) =>
        `skill「${r.name}」cut to ${r.width.toFixed(0)}px (needs ${r.need.toFixed(0)}) while the damage bar has ${r.spare}px to spare`,
    )
  expect(unknown(cut), `${what}: skill names`).toEqual([])
}

/** The page fails on any uncaught error or console.error. */
export const test = base.extend<{ errors: string[] }>({
  errors: [
    async ({ page }, use) => {
      const errors: string[] = []
      page.on('pageerror', (e) => errors.push(`pageerror: ${e.message}`))
      page.on('console', (m) => m.type() === 'error' && errors.push(`console.error: ${m.text()}`))
      await use(errors)
      expect(errors, 'errors on the page').toEqual([])
    },
    { auto: true },
  ],
})
export { expect }

/** Phone-sized projects open the page as the phone does: a viewer (opened from another device). */
export const isPhone = (page: Page) => (page.viewportSize()?.width ?? 0) < 900

/** A game icon as the app serves one: a 64×64 PNG (the client's are larger than drawn, and scaled down). */
const ICON = (() => {
  const crc = (b: Buffer) => {
    let c = ~0
    for (const x of b) {
      c ^= x
      for (let k = 0; k < 8; k++) c = c & 1 ? (c >>> 1) ^ 0xedb88320 : c >>> 1
    }
    return ~c >>> 0
  }
  const chunk = (type: string, data: Buffer) => {
    const t = Buffer.concat([Buffer.from(type), data])
    const out = Buffer.alloc(12 + data.length)
    out.writeUInt32BE(data.length, 0)
    t.copy(out, 4)
    out.writeUInt32BE(crc(t), 8 + data.length)
    return out
  }
  const W = 64
  const ihdr = Buffer.alloc(13)
  ihdr.writeUInt32BE(W, 0)
  ihdr.writeUInt32BE(W, 4)
  ihdr.set([8, 6, 0, 0, 0], 8)
  const row = Buffer.concat([Buffer.from([0]), Buffer.alloc(W * 4, Buffer.from([0x52, 0x52, 0x5b, 0xff]))])
  const raw = Buffer.concat(Array.from({ length: W }, () => row))
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ])
})()

export async function open(
  page: Page,
  opts: {
    fights?: number[]
    live?: number
    speed?: number
    font?: Font
    viewer?: boolean
    hostSettings?: boolean
    /** A viewer page older than its host (the fixture's host has a build it was not made from). */
    oldui?: boolean
    /** The game's service the host follows (default tw). */
    region?: 'tw' | 'jp'
    /** The host reads the game's traffic and does not know whose account it is. */
    unidentified?: boolean
    /** The capture reports a problem (the packets are not being recorded). */
    warn?: boolean
    /** The core says kinds of the game's messages look moved by an update (Status.drifted_kinds: 2). */
    drift?: boolean
    /** The game data says some entries' opening times were not read (GameData.unread_start_rows). */
    unreadStart?: boolean
    /** The core started over twice after faults of its own (CoreReset; Status.coreResets: 2). */
    coreResets?: boolean
    /** Our two sample characters share one name (told apart by their keys). */
    sameName?: boolean
    /** Our character stands 5 m from the first sample job's giver (`place_spots`). */
    standing?: boolean
    /** Channels a notice tried from the settings does not reach (`notify_try`). */
    notifyFails?: string[]
  } = {},
) {
  const q = new URLSearchParams({ fixture: (opts.fights ?? [BOSS]).join(',') })
  if (opts.live !== undefined) q.set('live', String(opts.live))
  if (opts.speed) q.set('speed', String(opts.speed))
  if (isPhone(page) || opts.viewer) q.set('viewer', '')
  if (opts.hostSettings) q.set('hostSettings', '')
  if (opts.oldui) q.set('oldui', '')
  if (opts.region) q.set('region', opts.region)
  if (opts.unidentified) q.set('unidentified', '')
  if (opts.warn) q.set('warn', '')
  if (opts.drift) q.set('drift', '')
  if (opts.unreadStart) q.set('unreadStart', '')
  if (opts.coreResets) q.set('coreResets', '')
  if (opts.sameName) q.set('sameName', '')
  if (opts.standing) q.set('standing', '')
  if (opts.notifyFails) q.set('notifyFails', opts.notifyFails.join(','))
  if (opts.font) await useFont(page, opts.font)
  // Icons arrive after the page is laid out, as from the app over the network.
  await page.route('**/__e2e_icon/**', async (route) => {
    await new Promise((r) => setTimeout(r, 150))
    await route.fulfill({ contentType: 'image/png', body: ICON })
  })
  await page.goto(
    '/?' +
      q
        .toString()
        .replace('viewer=', 'viewer')
        .replace('hostSettings=', 'hostSettings')
        .replace('oldui=', 'oldui')
        .replace('unidentified=', 'unidentified')
        .replace('warn=', 'warn')
        .replace('drift=', 'drift')
        .replace('unreadStart=', 'unreadStart'),
  )
  // The dev server's first page waits for Vite to bundle the dependencies (and may reload once).
  await page.waitForFunction(() => !!document.querySelector('#app')?.children.length, null, { timeout: 45_000 })
  if (opts.font) {
    await page.evaluate(() => document.fonts.ready)
    await settle(page)
  }
}

/** The page's numbers in `font` from its start, as a phone with that font has them. The font is a web font that
 * starts loading before the app does, so it may arrive while the app runs: the app has to measure again then
 * (lib/columns.ts waits for document.fonts.ready), as it must for its own web fonts. */
async function useFont(page: Page, font: Font) {
  const css = `@font-face { font-family: "E2E Mono"; src: url(/e2e/fonts/${font.file}); }
.font-mono, [font-mono], [class*="font-mono"] { font-family: "E2E Mono", monospace !important; ${'spacing' in font ? `letter-spacing: ${font.spacing} !important;` : ''} }`
  await page.addInitScript((css) => {
    const add = () => {
      const style = document.createElement('style')
      style.textContent = css
      document.head.append(style)
      // Text in the font, so it starts loading now.
      const probe = document.createElement('span')
      probe.className = 'font-mono'
      probe.textContent = '0'
      probe.style.cssText = 'position:fixed;left:-99px;top:0'
      document.documentElement.append(probe)
    }
    if (document.head) add()
    else document.addEventListener('DOMContentLoaded', add, { once: true })
  }, css)
}

/** In the page: the app's stores and router, as `window.__e2e` (see `app()`). */
type E2e = {
  meter: { show(id: number): Promise<void>; view?: { id: number } | null; replay?: { end?: number | null } | null }
  app: { status?: { state: string } }
  prefs: { setPrefs(p: Record<string, unknown>): void }
  router: { currentRoute: { value: { fullPath: string } }; isReady(): Promise<void> }
}
export type WithE2e = { __e2e: E2e }

/**
 * Puts the app's stores and router on `window.__e2e` (again after a reload), for evaluate and waitForFunction to use
 * synchronously (a waitForFunction predicate that returns a promise counts as true at once). They are reached through
 * their own modules and `use…Store()` (Pinia's public API), not Pinia's internals: the dev server serves each module
 * once per page, so `import('/src/stores/….ts')` there is the module the app runs, and its store the app's.
 */
export async function app(page: Page) {
  // Mounted: Pinia is in use (as open() waits for it; also after a reload).
  await page.waitForFunction(() => !!document.querySelector('#app')?.children.length, null, { timeout: 45_000 })
  await page.evaluate(async () => {
    const w = window as unknown as WithE2e
    if (w.__e2e) return
    const load = (path: string) => import(/* @vite-ignore */ `/src/${path}`)
    const [meter, app, prefs, router] = await Promise.all([
      load('stores/meter.ts'),
      load('stores/app.ts'),
      load('stores/prefs.ts'),
      load('router/index.ts'),
    ])
    w.__e2e = {
      meter: meter.useMeterStore(),
      app: app.useAppStore(),
      prefs: prefs.usePrefsStore(),
      router: router.default,
    }
  })
}

/** Show a saved fight as it ends (its replay bar under it). */
export async function show(page: Page, id: number) {
  await app(page)
  await page.evaluate((id) => void (window as unknown as WithE2e).__e2e.meter.show(id), id)
  await page.waitForFunction((id) => {
    const m = (window as unknown as WithE2e).__e2e.meter
    return m.view?.id === id && m.replay?.end != null
  }, id)
  await settle(page)
}

/**
 * Go to a page (its hash, '' for the meter) and wait until the router is there: it changes its route only once the
 * page's code is loaded, so what is read next is that page, and no import is in flight when the page reloads.
 */
export async function go(page: Page, hash: string) {
  await app(page)
  const want = hash || '#/'
  // Its first navigation (after a load or reload) done first. Without this, i18n.spec saw the router stay on the page
  // it reloaded on (#/host-settings) after the hash was set to #/; that the hash changed before the router listened is
  // my inference (waiting for isReady() made it pass: 51 of 51).
  await page.evaluate(() => (window as unknown as WithE2e).__e2e.router.isReady())
  await page.evaluate((h) => (location.hash = h), want)
  const route = () => `#${(window as unknown as WithE2e).__e2e.router.currentRoute.value.fullPath}`
  await page
    .waitForFunction((h) => `#${(window as unknown as WithE2e).__e2e.router.currentRoute.value.fullPath}` === h, want)
    .catch(async (e) => {
      throw new Error(`go(${JSON.stringify(hash)}): the router is at ${await page.evaluate(route)}\n${e}`)
    })
}

/**
 * A chart's geometry as it last drew (its canvas's `data-plot`, HitCauses.vue), once it has drawn at the size it has
 * now and stands still: on CI the canvas has had no height for seconds, and then moved, after the page showed.
 * `at(t, amount)` is where a hit is drawn, in page px, by the chart's own axes (src/lib/chart/view.ts).
 */
export async function plotOf(canvas: Locator) {
  type Axes = { w: number; h: number; left: number; right: number; top: number; height: number } & {
    from: number
    to: number
    lo: number
    hi: number
  }
  let last = ''
  const ready = async () => {
    const [box, plot] = await Promise.all([canvas.boundingBox(), canvas.getAttribute('data-plot')])
    const p = plot ? (JSON.parse(plot) as Axes) : null
    const key = JSON.stringify([box, plot])
    const still = key === last
    last = key
    // clientWidth and clientHeight, which it drew at, are whole px; the box need not be.
    const drawn = !!box && !!p && Math.abs(p.w - box.width) < 1 && Math.abs(p.h - box.height) < 1
    return drawn && box!.height > 0 && still
  }
  await expect.poll(ready, { message: 'the chart drew at its size and stands still', timeout: 30_000 }).toBe(true)
  const box = (await canvas.boundingBox())!
  const p = JSON.parse((await canvas.getAttribute('data-plot'))!) as Axes
  const x = timeAxis([p.from, p.to], p.to, p.left, p.right)
  const y = valueAxis(p.lo, p.hi, p.top, p.height)
  return { box, at: (t: number, amount: number) => ({ x: box.x + x.X(t), y: box.y + y.Y(amount) }) }
}

/** How many frames in a row with nothing changed in the page make it settled. */
const QUIET_FRAMES = 3

/**
 * Let what changed be laid out, measured (columns, a frame later) and drawn: icons in (or given up on), then until
 * QUIET_FRAMES frames in a row pass with nothing in the page changed (elements, attributes, text). What a frame
 * schedules for the next (a measurement, a chart's drawing) changes the page, or has been done, by then.
 */
export async function settle(page: Page) {
  // Icons in (or given up on) first: what is measured is the page as it stays.
  await page.waitForFunction(() => [...document.images].every((i) => i.complete))
  await page.evaluate(
    (frames) =>
      new Promise<void>((done) => {
        let quiet = 0
        const changes = new MutationObserver(() => (quiet = 0))
        changes.observe(document, { subtree: true, childList: true, attributes: true, characterData: true })
        const frame = () => {
          if (++quiet >= frames) {
            changes.disconnect()
            done()
          } else requestAnimationFrame(frame)
        }
        requestAnimationFrame(frame)
      }),
    QUIET_FRAMES,
  )
}

/** The ranking's damage shown in full (1,234,567) or short (123.4萬); tapping a damage switches all. */
export async function setExact(page: Page, exact: boolean) {
  const amount = page.locator('td div[h-5] > span').first().locator('xpath=..').locator('> *').last()
  const now = /\d,\d{3}/.test((await amount.textContent()) ?? '')
  if (now !== exact) await amount.click()
  await settle(page)
}

export async function toAnalysis(page: Page) {
  await page.evaluate(() => (location.hash = '#/analysis'))
  await page.locator('[role=tablist]').waitFor()
  await settle(page)
  const roster = page.getByRole('tab', { name: L('analysis.roster') })
  if (await roster.count()) await roster.click()
  await settle(page)
}

/** Pick a player in the analysis page's list by name. */
export async function pick(page: Page, name: string) {
  const row = page.locator('table span[title]', { hasText: name }).first()
  await row.scrollIntoViewIfNeeded()
  await row.click()
  await settle(page)
}

export async function tab(page: Page, name: string) {
  await page.getByRole('tab', { name }).click()
  await settle(page)
}

/** Players by damage, most first, with whether the fixture has their hits. */
export function players(id: number) {
  const f = fixture(id)
  const v = f.frames[f.frames.length - 1]!.view
  return v.actors
    .filter((a) => a.kind === 'player' || a.kind === 'self')
    .sort((a, b) => b.total - a.total)
    .map((a) => ({ id: a.id, name: a.name!, hits: f.hits.some((h) => h.who[0] === a.id) }))
}

// ---- Measurements, run in the page. Each returns plain data; the tests hold it to the rules. ----

/** A table of rows (the meter's ranking, or the analysis page's list): its number columns and names. */
export function measureRanking(sel: { head: string[]; who: string }) {
  const t = [...document.querySelectorAll('table')].find(
    (x) => x.tHead && sel.head.every((h) => x.tHead!.textContent!.includes(h)) && x.getBoundingClientRect().width > 0,
  )
  if (!t) return null
  const rng = document.createRange()
  const textW = (el: Element) => (rng.selectNodeContents(el), rng.getBoundingClientRect().width)
  const R = (e: Element) => e.getBoundingClientRect()
  const vis = (e: Element) => getComputedStyle(e).display !== 'none'
  const heads = [...t.tHead!.rows[0]!.cells]
  const rows = [...t.tBodies[0]!.rows].filter((r) => r.cells.length === heads.length && R(r).height > 0)
  const cols: { head: string; pad: number; slack: number; cut: string[] }[] = []
  heads.forEach((th, i) => {
    if (!vis(th) || !rows.some((r) => r.cells[i]!.hasAttribute('data-col'))) return
    const cells = rows.map((r) => r.cells[i]!)
    const cs = getComputedStyle(cells[0] ?? th)
    const pad = parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight)
    const widest = Math.max(textW(th), ...cells.map(textW))
    const inner = Math.min(...cells.map((c) => R(c).width)) - pad
    cols.push({
      head: th.textContent!.trim(),
      pad,
      slack: +(inner - widest).toFixed(2),
      cut: cells
        .filter((c) => c.scrollWidth > c.clientWidth + 0.5 || textW(c) > R(c).width - pad + 0.01)
        .map((c) => c.textContent!.trim()),
    })
  })
  const names = rows.flatMap((r) => {
    const who = r.querySelector(sel.who)
    const lab = who?.querySelector('span[title]')
    if (!who || !lab) return []
    const amount = who.parentElement!.lastElementChild!
    return [
      {
        name: lab.getAttribute('title')!,
        cut: lab.scrollWidth > lab.clientWidth + 0.5,
        gap: +(R(amount).left - R(who).right).toFixed(1),
        lines: Math.round(R(lab).height),
      },
    ]
  })
  const vh = vis
  return {
    rows: rows.length,
    heights: [...new Set(rows.map((r) => +R(r).height.toFixed(1)))],
    cols,
    names,
    hscroll: t.scrollWidth > t.clientWidth + 0.5,
    headAlign: rows[0]
      ? heads.filter(vh).map((th, i) => +(R(th).right - R([...rows[0]!.cells].filter(vh)[i]!).right).toFixed(1))
      : [],
  }
}

/** The skill (or target) table beside the ranking: each row's name, whether it is cut, and the room its damage
 * bar had to spare. */
export function measureDetail() {
  const t = [...document.querySelectorAll<HTMLTableElement>('main table[data-detail-table]')].find(
    (x) => x.tBodies[0]?.rows.length && x.getBoundingClientRect().width > 0,
  )
  if (!t) return null
  const rng = document.createRange()
  const textW = (el: Element) => (rng.selectNodeContents(el), rng.getBoundingClientRect().width)
  const R = (e: Element) => e.getBoundingClientRect()
  const rows = [...t.tBodies[0]!.rows]
  return {
    heights: [...new Set(rows.map((r) => +R(r).height.toFixed(1)))],
    rows: rows.map((r) => {
      const lab = r.cells[0]!.querySelector('span[title]')!
      const bar = r.cells[1]!.querySelector('div')!
      const spare =
        R(bar).width - [...bar.querySelectorAll(':scope > span, :scope > em')].reduce((s, e) => s + R(e).width, 0)
      const cap = parseFloat(getComputedStyle(lab).maxWidth)
      return {
        name: lab.getAttribute('title')!,
        cut: lab.scrollWidth > lab.clientWidth + 0.5,
        width: R(lab).width,
        need: textW(lab),
        cap: Number.isFinite(cap) ? cap : null,
        spare: +spare.toFixed(1),
      }
    }),
  }
}

/** Groups of number cards (the meter's and the analysis page's): rows they take, and any text cut in them. */
export function measureCards() {
  return [...document.querySelectorAll('main [data-stat-cards]')]
    .filter((g) => g.getBoundingClientRect().width > 0)
    .map((g) => {
      const cards = [...g.querySelectorAll('.card')].filter((c) => c.getBoundingClientRect().width > 0)
      const tops = cards.map((c) => Math.round(c.getBoundingClientRect().top))
      const perRow = [...new Set(tops)].map((t) => tops.filter((x) => x === t).length)
      const clipped: string[] = []
      for (const c of cards)
        for (const e of c.querySelectorAll('span'))
          if (e.children.length === 0 && e.textContent!.trim() && e.scrollWidth > e.clientWidth + 0.5)
            clipped.push(e.textContent!.trim())
      // FitNumber: in full exactly where the full text fits its box (and not asked for whole by a tap).
      const fit: string[] = []
      let whole = 0
      for (const n of g.querySelectorAll<HTMLElement>('[data-fitnum]:not([data-whole])')) {
        const room = n.getBoundingClientRect().width
        const need = n.querySelector('[data-full]')!.getBoundingClientRect().width
        const full = n.firstElementChild!.textContent === n.querySelector('[data-full]')!.textContent
        if (full) whole++
        if (full !== need <= room + 0.5)
          fit.push(`${n.title} ${full ? 'whole' : 'short'}: need ${need.toFixed(1)} of ${room.toFixed(1)}`)
      }
      return { cards: cards.length, perRow, clipped, fit, whole, width: Math.round(g.getBoundingClientRect().width) }
    })
}

/** The replay bar: one row, nothing sticking out. */
export function measureReplayBar() {
  const bar = document.querySelector('.replaybar')
  if (!bar) return null
  const kids = [...bar.children].filter((k) => k.getBoundingClientRect().width > 0)
  const mids = kids.map((k) => {
    const r = k.getBoundingClientRect()
    return Math.round(r.top + r.height / 2)
  })
  return {
    height: Math.round(bar.getBoundingClientRect().height),
    rows: new Set(mids).size,
    over: bar.scrollWidth - bar.clientWidth,
  }
}

/** The page as a whole: wider than the window, and the tabs. */
export function measurePage() {
  const main = document.querySelector('main')!
  const tabs = document.querySelector('[role=tablist]')
  return {
    over: Math.max(document.scrollingElement!.scrollWidth - innerWidth, main.scrollWidth - main.clientWidth),
    tabs: tabs
      ? {
          over: tabs.scrollWidth - tabs.clientWidth,
          rows: new Set([...tabs.querySelectorAll('[role=tab]')].map((t) => Math.round(t.getBoundingClientRect().top)))
            .size,
        }
      : null,
    title: [...document.querySelectorAll('main h2 b')]
      .filter((b) => b.getBoundingClientRect().width > 0)
      .map((b) => ({ text: b.textContent!.trim(), cut: b.scrollWidth > b.clientWidth + 0.5 })),
  }
}

/** The "before this hit" list of the hits tab: each row one line, nothing but a target cut. */
export function measureBefore() {
  const list = document.querySelector('main [data-before]')
  if (!list) return null
  const items = [...list.querySelectorAll('li')]
  return {
    rows: items.length,
    heights: [...new Set(items.map((r) => +r.getBoundingClientRect().height.toFixed(1)))],
    bad: items.flatMap((r) =>
      [...r.querySelectorAll('span')]
        .filter(
          (e) =>
            e.textContent!.trim() &&
            (e.getClientRects().length > 1 ||
              (e.scrollWidth > e.clientWidth + 0.5 && !e.textContent!.trim().startsWith('→'))),
        )
        .map((e) => e.textContent!.trim()),
    ),
  }
}

/** Everything on the page: text cut without a tooltip to show it whole, text broken over lines where one is
 * meant, numbers wider than their cell, and anything past the window's right edge. */
export function sweep() {
  // Shown, and not text for screen readers only (a 1 px clipped box).
  const vis = (e: Element) => {
    const r = e.getBoundingClientRect()
    return (
      r.width > 1 && r.height > 1 && getComputedStyle(e).visibility !== 'hidden' && !e.closest('[sr-only], .sr-only')
    )
  }
  const where = (e: Element) => {
    const c = e.closest('table, [role=tablist], .replaybar, header, footer, .card, section')
    const h = c && (c.querySelector('h2, h3, thead') || c)
    return h ? h.textContent!.trim().replace(/\s+/g, ' ').slice(0, 14) : '?'
  }
  const rng = document.createRange()
  const cut: string[] = []
  for (const e of document.querySelectorAll('body *')) {
    if (!vis(e) || !e.textContent!.trim() || e.tagName === 'CANVAS') continue
    const cs = getComputedStyle(e)
    if (cs.overflowX === 'visible' || cs.overflowX === 'auto' || cs.overflowX === 'scroll') continue
    // Cut on purpose: what shows it whole in its tooltip, and notes that give way to what is beside them.
    if (e.closest('[title], .hint')) continue
    if (
      (e.scrollWidth > e.clientWidth && cs.textOverflow === 'ellipsis') ||
      (e.scrollWidth > e.clientWidth + 1 && e.children.length === 0)
    )
      cut.push(`${where(e)} » "${e.textContent!.trim().slice(0, 16)}" need ${e.scrollWidth} got ${e.clientWidth}`)
  }
  const wrapped: string[] = []
  for (const e of document.querySelectorAll('td, th, [role=tab], button, .font-mono, [font-mono]')) {
    if (!vis(e) || e.children.length || !e.textContent!.trim()) continue
    rng.selectNodeContents(e)
    if (new Set([...rng.getClientRects()].map((r) => Math.round(r.top))).size > 1)
      wrapped.push(`${where(e)} » "${e.textContent!.trim().slice(0, 16)}"`)
  }
  const over: string[] = []
  for (const e of document.querySelectorAll('td, th')) {
    if (!vis(e) || !e.textContent!.trim() || e.querySelector('div, [sr-only], .sr-only')) continue
    const cs = getComputedStyle(e)
    // How far its content reaches past its padding on the right: text by its glyphs, an element in it by its box.
    rng.selectNodeContents(e)
    let right = rng.getBoundingClientRect().right
    for (const c of e.querySelectorAll('*')) if (vis(c)) right = Math.max(right, c.getBoundingClientRect().right)
    const d = right - (e.getBoundingClientRect().right - parseFloat(cs.paddingRight))
    if (d > 0.05) over.push(`${where(e)} » "${e.textContent!.trim().slice(0, 16)}" +${d.toFixed(2)}`)
  }
  // Safari leaves a picture's width out of a table column's (as if it could shrink to nothing), and the text beside
  // it is cut by as much; Playwright's WebKit does not do this, so the rule is checked as written: an image, or an
  // empty box standing in for one, in a table cell keeps its width as a minimum.
  const icons: string[] = []
  for (const e of document.querySelectorAll('td *, th *')) {
    const w = e.getBoundingClientRect().width
    const picture = /^(IMG|SVG|CANVAS|VIDEO)$/i.test(e.tagName) || (!e.textContent!.trim() && !e.children.length)
    const cs = getComputedStyle(e)
    // Only beside text that gives way (cut with …): that text is what Safari takes the room from.
    const beside = [...e.parentElement!.children].some(
      (c) => c !== e && getComputedStyle(c).textOverflow === 'ellipsis',
    )
    if (!vis(e) || !picture || !beside || cs.display === 'inline' || cs.position === 'absolute') continue
    const min = parseFloat(cs.minWidth)
    if (!(min >= w - 0.5))
      icons.push(`${where(e)} » ${e.tagName.toLowerCase()} ${w.toFixed(0)}px, min-width ${cs.minWidth}`)
  }
  const main = document.querySelector('main')
  const pageOver = Math.max(
    document.scrollingElement!.scrollWidth - innerWidth,
    main ? main.scrollWidth - main.clientWidth : 0,
  )
  const outside = [...document.querySelectorAll('body *')]
    .filter(
      (e) =>
        vis(e) && e.getBoundingClientRect().right > innerWidth + 1 && !e.closest('[data-reka-popper-content-wrapper]'),
    )
    .slice(0, 3)
    .map((e) => `${e.tagName} "${e.textContent!.trim().slice(0, 12)}"`)
  return { cut, wrapped, over, icons, pageOver, outside }
}

/** An item's name is never cut: given a name too long for its place (no spaces, so it can only break between
 * characters), what the page shows is every character of it, in as many lines as it takes, and nothing wider than the
 * window. `selector` is where the name is shown; the first one found is made the long name. A window just resized has
 * its page laid out again over the next frames, so what is wider than the window is looked at until it settles. */
export async function expectLongNameWhole(page: Page, selector: string, what: string) {
  const long = '特級精煉礦石合金甲乙丙'.repeat(3) + 'Supercalifragilisticexpialidocious'
  const name = page.locator(selector).first()
  await name.evaluate((el, text) => (el.textContent = text), long)
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const main = document.querySelector('main')
          return Math.max(
            document.scrollingElement!.scrollWidth - innerWidth,
            main ? main.scrollWidth - main.clientWidth : 0,
          )
        }),
      { message: `${what}: wider than the window` },
    )
    .toBeLessThanOrEqual(0)
  const m = await name.evaluate((el) => {
    const range = document.createRange()
    range.selectNodeContents(el)
    const css = getComputedStyle(el)
    return {
      cut: el.scrollWidth > el.clientWidth + 0.5 || el.scrollHeight > el.clientHeight + 0.5,
      rows: new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size,
      overflow: css.textOverflow,
      clamp: css.getPropertyValue('-webkit-line-clamp'),
    }
  })
  expect(m.cut, `${what}: name cut`).toBe(false)
  expect(m.rows, `${what}: name takes several lines`).toBeGreaterThan(1)
  expect(m.overflow, `${what}: no ellipsis`).not.toBe('ellipsis')
  expect(['none', ''], `${what}: no line clamp`).toContain(m.clamp)
}
