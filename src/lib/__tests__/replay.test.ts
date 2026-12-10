// Plays recorded views through the stream the app makes (meter/src/feed.rs `Feed`, run as the mmk-meter example
// `feed`, so this needs cargo) and a `Receiver`, and checks that every view the receiver ends up with is the one
// sent. The views: the frames of the fights in e2e/fixtures (always there), and local recordings where there are
// any (src/dev/views.jsonl, and every .jsonl in the folder MMK_VIEWS names). Besides every update arriving,
// updates are dropped at random (as a slow web client's are), and the receiver starts over at random (a page
// reconnecting or opened mid-fight), fetching the whole view each time it has to, a few updates late.
import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { Receiver, type Tail } from '@/lib/tail'
import type { MeterView } from '@/types'

/** The updates `Feed` makes of `views`, in order (without `stream`, which is the app run's). */
function pack(views: MeterView[]): Tail[] {
  const out = execFileSync('cargo', ['run', '-q', '--release', '-p', 'mmk-meter', '--example', 'feed'], {
    input: views.map((v) => JSON.stringify(v)).join('\n') + '\n',
    maxBuffer: 2 ** 31,
    encoding: 'utf8',
    stdio: ['pipe', 'pipe', 'inherit'],
  })
  const updates = out
    .split('\n')
    .filter(Boolean)
    .map((l) => ({ ...JSON.parse(l), stream: 1 }) as Tail)
  if (updates.length !== views.length) throw new Error(`${views.length} views made ${updates.length} updates`)
  return updates
}

/** A view as JSON, its keys in one order (the recordings' and the app's orders differ). */
const norm = (x: MeterView) => {
  const { seq: _, tailFrom: __, wholeActors: ___, stream: ____, ...v } = x as Tail
  return JSON.stringify(
    {
      ...v,
      actors: v.actors.map((a) => ({ ...a, hitTimeline: a.hitTimeline ?? [], casts: a.casts ?? [] })),
    },
    (_k, o: unknown) =>
      o && typeof o === 'object' && !Array.isArray(o)
        ? Object.fromEntries(Object.entries(o).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
        : o,
  )
}

/** Seeded, so a failure repeats. */
function random(seed: number) {
  return () => (seed = (seed * 1103515245 + 12345) % 2 ** 31) / 2 ** 31
}

function play(views: MeterView[], updates: Tail[], o: { drop: number; restart: number; seed: number }) {
  const rand = random(o.seed)
  let r = new Receiver()
  /** Views sent, by number, to check against. */
  const sent = new Map<number, MeterView>()
  /** A whole view on its way, and how many updates later it arrives. */
  let fetching: { view: Tail; after: number } | null = null
  let wrong = 0
  let fetches = 0
  const check = (got: Tail | null) => {
    if (!got) return
    const want = sent.get(got.seq!)
    if (!want || norm(got) !== norm(want)) wrong++
  }
  views.forEach((v, i) => {
    const u = structuredClone(updates[i]!)
    sent.set(u.seq!, v)
    sent.delete(u.seq! - 200)
    if (o.restart && rand() < o.restart) {
      r = new Receiver()
      fetching = null
    }
    if (fetching && fetching.after-- <= 0) {
      check(r.take(fetching.view))
      fetching = null
    }
    if (o.drop && rand() < o.drop) return
    const got = r.take(u)
    check(got)
    if (!got && !fetching) {
      fetches++
      // As the app's `fight` command: the view now, with the number of the last update sent.
      fetching = { view: { ...structuredClone(v), seq: u.seq, stream: 1 }, after: Math.floor(rand() * 4) }
    }
  })
  return { wrong, fetches }
}

const FIXTURES = 'e2e/fixtures'
const files = [
  ...readdirSync(FIXTURES)
    .filter((n) => /^\d+\.json$/.test(n))
    .map((n) => join(FIXTURES, n)),
  'src/dev/views.jsonl',
  ...(process.env.MMK_VIEWS && existsSync(process.env.MMK_VIEWS)
    ? readdirSync(process.env.MMK_VIEWS)
        .filter((n) => n.endsWith('.jsonl'))
        .map((n) => join(process.env.MMK_VIEWS!, n))
    : []),
].filter((p) => existsSync(p))

/** A fixture's frames (e2e/fixtures: `frames[].view`), or a recording's lines (`meter`). */
function read(file: string): MeterView[] {
  const text = readFileSync(file, 'utf8')
  const views: MeterView[] = file.endsWith('.jsonl')
    ? text
        .split('\n')
        .filter(Boolean)
        .map((l) => JSON.parse(l).meter)
    : JSON.parse(text).frames.map((f: { view: MeterView }) => f.view)
  return views.filter((v) => v?.timeline)
}

describe.each(files)('recorded views of %s', (file) => {
  const views = read(file)
  const updates = pack(views)

  it('has views', () => expect(views.length).toBeGreaterThan(1))

  it('every update joins back to its view, with nothing to fetch', () => {
    expect(play(views, updates, { drop: 0, restart: 0, seed: 1 })).toEqual({ wrong: 0, fetches: 0 })
  }, 600_000)

  it.each([
    [0.05, 0],
    [0.2, 0],
    [0, 0.04],
    [0.1, 0.04],
  ])(
    'stays right when %f of the updates are lost and it starts over at %f',
    (drop, restart) => {
      for (const seed of [1, 2, 3]) expect(play(views, updates, { drop, restart, seed }).wrong).toBe(0)
    },
    600_000,
  )
})
