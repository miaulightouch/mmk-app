// Plays recorded views through the same stream src-tauri/src/web.rs `Feed` makes and a `Receiver`, and
// checks that every view the receiver ends up with is the one sent. The views: the frames of the fights in
// e2e/fixtures (always there), and local recordings where there are any (src/dev/views.jsonl, and every .jsonl
// in the folder MMK_VIEWS names). Besides every update arriving, updates are dropped at random
// (as a slow web client's are), and the receiver starts over at random (a page reconnecting or opened
// mid-fight), fetching the whole view each time it has to, a few updates late.
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { Receiver, type Tail } from '@/lib/tail'
import { FULL_EVERY, TAIL_SECS, type MeterView } from '@/types'

type Lines = [number[], [number, number][]]
const eq = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b)
const isEmpty = (x: unknown) => (Array.isArray(x) ? x[0] === 0 && x[1] === 0 : x === 0)
function kept<T>(old: T[], now: T[], from: number) {
  const n = Math.min(old.length, from)
  return now.length >= old.length && eq(now.slice(0, n), old.slice(0, n)) && now.slice(n, from).every(isEmpty)
}

/** web.rs `Feed`, ported: change both together. */
function feed() {
  let of = ''
  let sent = 0
  let seq = 0
  let lines: Lines = [[], []]
  let actors = new Map<number, [Lines, [number, number][]]>()
  const pack = (v: MeterView): Tail => {
    const from = Math.min(
      Math.max(0, v.timeline.length - Math.ceil(TAIL_SECS / Math.max(v.step, 0.01))),
      Math.max(0, lines[0].length - 1),
    )
    const whole =
      of !== `${v.id}:${v.step}` ||
      sent % FULL_EVERY === 0 ||
      !kept(lines[0], v.timeline, from) ||
      !kept(lines[1], v.hitTimeline, from)
    of = `${v.id}:${v.step}`
    sent = whole ? 1 : sent + 1
    seq++
    lines = [v.timeline, v.hitTimeline]
    const before = actors
    actors = new Map(
      v.actors.filter((a) => a.timeline.length).map((a) => [a.id, [[a.timeline, a.hitTimeline ?? []], a.casts ?? []]]),
    )
    const u = structuredClone(v) as Tail
    u.seq = seq
    u.stream = 1
    if (!whole) {
      const at = from * v.step
      u.tailFrom = from
      u.wholeActors = []
      u.timeline = u.timeline.slice(from)
      u.hitTimeline = u.hitTimeline.slice(from)
      for (const a of u.actors) {
        const b = before.get(a.id)
        const early = (cs: [number, number][]) => cs.filter((c) => c[0] < at)
        if (
          !a.timeline.length ||
          !b ||
          !kept(b[0][0], a.timeline, from) ||
          !kept(b[0][1], a.hitTimeline ?? [], from) ||
          !eq(early(b[1]), early(a.casts ?? []))
        ) {
          u.wholeActors.push(a.id)
          continue
        }
        a.timeline = a.timeline.slice(from)
        if (a.hitTimeline) a.hitTimeline = a.hitTimeline.slice(from)
        a.casts = (a.casts ?? []).filter((c) => c[0] >= at)
      }
    }
    return u
  }
  return { pack, seq: () => seq }
}

const norm = (x: MeterView) => {
  const { seq: _, tailFrom: __, wholeActors: ___, stream: ____, ...v } = x as Tail
  return JSON.stringify({
    ...v,
    actors: v.actors.map((a) => ({ ...a, hitTimeline: a.hitTimeline ?? [], casts: a.casts ?? [] })),
  })
}

/** Seeded, so a failure repeats. */
function random(seed: number) {
  return () => (seed = (seed * 1103515245 + 12345) % 2 ** 31) / 2 ** 31
}

function play(views: MeterView[], o: { drop: number; restart: number; seed: number }) {
  const rand = random(o.seed)
  const f = feed()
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
  for (const v of views) {
    const u = f.pack(v)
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
    if (o.drop && rand() < o.drop) continue
    const got = r.take(u)
    check(got)
    if (!got && !fetching) {
      fetches++
      // As the app's `fight` command: the view now, with the number of the last update sent.
      fetching = { view: { ...structuredClone(v), seq: f.seq(), stream: 1 }, after: Math.floor(rand() * 4) }
    }
  }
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

  it('has views', () => expect(views.length).toBeGreaterThan(1))

  it('every update joins back to its view, with nothing to fetch', () => {
    expect(play(views, { drop: 0, restart: 0, seed: 1 })).toEqual({ wrong: 0, fetches: 0 })
  }, 600_000)

  it.each([
    [0.05, 0],
    [0.2, 0],
    [0, 0.04],
    [0.1, 0.04],
  ])(
    'stays right when %f of the updates are lost and it starts over at %f',
    (drop, restart) => {
      for (const seed of [1, 2, 3]) expect(play(views, { drop, restart, seed }).wrong).toBe(0)
    },
    600_000,
  )
})
