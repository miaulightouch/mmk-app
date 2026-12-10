// The UI on the real backend (audit item 3, the app's side): a dev build of MMK, with the real core, plays a packet
// recording (MMK_REPLAY) and serves its remote view; this asks it for the fights the way the page does and compares
// them with what the core's own test approved for that recording, then opens the page and reads the meter.
//
// Not run with the other specs (they run on made-up fights in e2e/, against the vite dev server). The recordings
// are not in this repository: they are run where they are kept, by the core's ops/real-backend script, which starts
// MMK and runs `npx playwright test -c playwright.config.real.ts` with:
//   MMK_REAL_URL     the remote view's address (http://127.0.0.1:<port>)
//   MMK_REAL_KEY     its view key
//   MMK_REAL_EXPECT  a JSON file: what the recording should come to (shape: Expect below)
//   MMK_REAL_PLAYED_AT  when the recording's last packet is due (Unix ms), from its own length at the speed played
//
// What is compared is what does not depend on where fights are split: the hits, damage and critical hits of each
// actor summed over every fight, and the sums of all. Where one fight ends and the next begins depends on the game's
// data (a boss, an open-world field) and on the app's idle time, which the core's test does not have; how many
// fights there are is compared only when the expectation names it (no game data, same idle time).
//
// Failure messages hold numbers and ids only, never names: they end up in logs.
import { expect, test, type APIRequestContext } from '@playwright/test'
import { readFileSync } from 'node:fs'

interface Totals {
  total: number
  hits: number
  crits: number
}
interface Expect {
  /** The recording, by file name, for the report. */
  recording: string
  /** How many fights, where the split is the same as the core's test (see above); left out otherwise. */
  fights?: number
  all: Totals
  /** Each actor's sums over every fight, by id. */
  actors: Record<string, Totals>
}
interface Summary {
  id: number
  total: number
  hits: number
  current: boolean
}
interface Actor {
  id: number
  total: number
  hits: number
  crits: number
}
interface View {
  id: number
  total: number
  hits: number
  actors: Actor[]
}

function env(name: string): string {
  const v = process.env[name]
  if (!v) throw new Error(`${name} is not set (see the top of e2e-real/real-backend.spec.ts)`)
  return v
}

const URL_ = env('MMK_REAL_URL')
const KEY = env('MMK_REAL_KEY')
const WANT: Expect = JSON.parse(readFileSync(env('MMK_REAL_EXPECT'), 'utf8'))
/** When the recording's last packet is due (Unix ms): the runner reads it from the recording's own length at the
 * speed played. Before then the fights are not read whole, however long they stay the same (a stretch with no fight
 * in the recording is that much time with none, at 20x a minute and a half of play in five seconds). */
const PLAYED_AT = Number(env('MMK_REAL_PLAYED_AT'))
/** How long after that the replay may still take to be read whole (the app falling behind the recording's pace). */
const READ_MS = Number(process.env.MMK_REAL_READ_MS ?? 60_000)
/** After the last packet is due, the fights' sums unchanged this long: the replay is read. */
const QUIET_MS = 5_000

async function call<T>(request: APIRequestContext, cmd: string, args: object = {}): Promise<T> {
  const r = await request.post(`${URL_}/api/${cmd}`, { headers: { 'x-mmk-key': KEY }, data: args })
  expect(r.status(), `/api/${cmd}`).toBe(200)
  return (await r.json()) as T
}

/** The fights once the replay is read: past the time its last packet is due, their sums unchanged for QUIET_MS. A
 * replay does not say when it is over (the engine keeps the run going after the last packet), so the sums are
 * watched, from when the recording says it ends. */
async function readFights(request: APIRequestContext): Promise<Summary[]> {
  expect(Number.isFinite(PLAYED_AT), 'MMK_REAL_PLAYED_AT is a Unix time in ms').toBe(true)
  const deadline = PLAYED_AT + READ_MS
  let last = ''
  let since = Date.now()
  for (;;) {
    const fights = await call<Summary[]>(request, 'fights')
    const sums = JSON.stringify(fights.map((f) => [f.id, f.hits, f.total]))
    if (sums !== last) [last, since] = [sums, Date.now()]
    else if (fights.length > 0 && Date.now() - Math.max(since, PLAYED_AT) >= QUIET_MS) return fights
    expect(
      Date.now(),
      `the replay still going ${READ_MS} ms after its last packet was due (${fights.length} fights so far)`,
    ).toBeLessThan(deadline)
    await new Promise((r) => setTimeout(r, 500))
  }
}

test.describe.configure({ mode: 'serial' })

let views: View[] = []

test('the fights the backend serves come to what the core approved', async ({ request }) => {
  const fights = await readFights(request)
  views = []
  for (const f of fights) views.push(await call<View>(request, 'fight', { id: f.id }))

  // Each fight's own sums agree with its actors (the list and the view are made apart).
  for (const v of views) {
    const s = fights.find((f) => f.id === v.id)!
    expect([v.hits, v.total], `fight ${v.id}: view against list`).toEqual([s.hits, s.total])
  }

  const got: Record<string, Totals> = {}
  for (const v of views)
    for (const a of v.actors) {
      const t = (got[String(a.id)] ??= { total: 0, hits: 0, crits: 0 })
      t.total += a.total
      t.hits += a.hits
      t.crits += a.crits
    }
  const all = Object.values(got).reduce(
    (s, t) => ({ total: s.total + t.total, hits: s.hits + t.hits, crits: s.crits + t.crits }),
    {
      total: 0,
      hits: 0,
      crits: 0,
    },
  )

  expect.soft(all, `${WANT.recording}: all actors`).toEqual(WANT.all)
  // Every actor the core's test has, and no other.
  expect.soft(Object.keys(got).sort(), `${WANT.recording}: actor ids`).toEqual(Object.keys(WANT.actors).sort())
  for (const [id, want] of Object.entries(WANT.actors))
    expect.soft(got[id], `${WANT.recording}: actor ${id}`).toEqual(want)
  if (WANT.fights != null) expect.soft(fights.length, `${WANT.recording}: fights`).toBe(WANT.fights)
})

test('the page shows the fight it opens on with the backend’s numbers', async ({ page }) => {
  expect(views.length, 'the first test read the fights').toBeGreaterThan(0)
  // The key by address once: the page takes it out of the address and keeps it (src/lib/web.ts).
  await page.goto(`${URL_}/?k=${encodeURIComponent(KEY)}`)
  const amounts = page.locator('td div[h-5] > span')
  await amounts.first().waitFor({ timeout: 30_000 })
  expect(page.url(), 'the key left in the address').not.toContain(KEY)

  // Exact amounts (1,234,567), not short ones (1.2M): the cell is clicked until it is.
  const amount = amounts.first().locator('xpath=..').locator('> *').last()
  for (let i = 0; i < 2 && !/\d,\d{3}|^\d{1,3}$/.test(((await amount.textContent()) ?? '').trim()); i++)
    await amount.click()
  const shown = Number(((await amount.textContent()) ?? '').replace(/\D/g, ''))

  // The page opens on the newest fight; its first row is its leading actor.
  const newest = views.reduce((a, b) => (b.id > a.id ? b : a))
  const top = Math.max(...newest.actors.map((a) => a.total))
  expect(shown, `fight ${newest.id}: the first row's amount`).toBe(top)
})
