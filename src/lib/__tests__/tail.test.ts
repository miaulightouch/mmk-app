import { describe, expect, it } from 'vitest'
import { joinTail, Receiver, type Tail } from '@/lib/tail'
import type { ActorView } from '@/types'

const actor = (id: number, timeline: number[], casts: [number, number][] = []): ActorView => ({
  id,
  name: null,
  kind: 'player',
  job: null,
  npc: null,
  companion: null,
  pet: null,
  total: 0,
  hits: 0,
  crits: 0,
  powerful: 0,
  rapid: 0,
  maxHit: 0,
  dps: 0,
  share: 0,
  active: 0,
  skills: [],
  targets: [],
  hitTimeline: [],
  timeline,
  casts,
})
const view = (o: Partial<Tail>): Tail => ({
  id: 1,
  start: 0,
  duration: 0,
  total: 0,
  hits: 0,
  crits: 0,
  dps: 0,
  actorCount: 0,
  step: 1,
  timeline: [],
  hitTimeline: [],
  actors: [],
  zone: null,
  breaks: [],
  personalOnly: false,
  stream: 1,
  ...o,
})
const hits = (n: number) => Array.from({ length: n }, () => [1, 0] as [number, number])

const whole = view({
  seq: 5,
  timeline: [1, 2, 3],
  hitTimeline: hits(3),
  actors: [
    actor(
      7,
      [1, 2, 3],
      [
        [0.5, 9],
        [2.5, 9],
      ],
    ),
  ],
})
/** The update after `whole`, from point `from` on. */
const tail = (o: Partial<Tail>) =>
  view({ seq: 6, tailFrom: 2, timeline: [3], hitTimeline: hits(1), wholeActors: [], ...o })

describe('joinTail', () => {
  it('passes a whole view through', () => {
    const t = view({ timeline: [5] })
    expect(joinTail(null, t)).toBe(t)
  })

  it('joins the end onto the update before', () => {
    const t = tail({
      timeline: [30, 4],
      hitTimeline: [
        [2, 1],
        [1, 0],
      ],
      actors: [actor(7, [30, 4], [[2.2, 8]])],
    })
    const r = joinTail(whole, t)!
    expect(r.timeline).toEqual([1, 2, 30, 4])
    expect(r.hitTimeline).toEqual([
      [1, 0],
      [1, 0],
      [2, 1],
      [1, 0],
    ])
    expect(r.actors[0]!.timeline).toEqual([1, 2, 30, 4])
    // Uses before the cut come from the view before; the rest from the update.
    expect(r.actors[0]!.casts).toEqual([
      [0.5, 9],
      [2.2, 8],
    ])
    expect(r.seq).toBe(6)
    expect('tailFrom' in r || 'wholeActors' in r).toBe(false)
  })

  it('joins only onto the update right before, of the same fight and step', () => {
    const t = tail({ actors: [actor(7, [3])] })
    expect(joinTail(null, t)).toBeNull()
    expect(joinTail({ ...whole, id: 2 }, t)).toBeNull()
    expect(joinTail({ ...whole, step: 0.5 }, t)).toBeNull()
    expect(joinTail(whole, { ...t, seq: 7 }), 'an update missed').toBeNull()
    expect(joinTail({ ...whole, seq: undefined }, t), 'a view with no number').toBeNull()
  })

  it('takes whole the actors the sender sent whole, empty or not', () => {
    const t = tail({ wholeActors: [7, 8], actors: [actor(7, []), actor(8, [0, 0, 4], [[0.5, 1]])] })
    const [a, b] = joinTail(whole, t)!.actors
    expect(a).toMatchObject({ timeline: [], casts: [] })
    expect(b).toMatchObject({ timeline: [0, 0, 4], casts: [[0.5, 1]] })
  })

  it('needs the actors sent as a tail to be there with a timeline', () => {
    expect(joinTail(whole, tail({ actors: [actor(7, [3]), actor(8, [4])] }))).toBeNull()
    expect(joinTail({ ...whole, actors: [actor(7, [])] }, tail({ actors: [actor(7, [3])] }))).toBeNull()
  })

  it('keeps an actor with no new points as it was', () => {
    const w = { ...whole, timeline: [1, 2, 3, 4, 5], hitTimeline: hits(5) }
    const r = joinTail(w, tail({ tailFrom: 4, timeline: [5, 6], hitTimeline: hits(2), actors: [actor(7, [])] }))!
    expect(r.actors[0]!.timeline).toEqual([1, 2, 3])
    expect(r.actors[0]!.casts).toEqual([
      [0.5, 9],
      [2.5, 9],
    ])
  })

  it('fills the points an actor did not reach before its new ones with empty ones', () => {
    const w = { ...whole, timeline: [1, 2, 3, 4, 5], hitTimeline: hits(5) }
    const r = joinTail(w, tail({ tailFrom: 5, timeline: [1, 1], hitTimeline: hits(2), actors: [actor(7, [9, 9])] }))!
    expect(r.actors[0]!.timeline).toEqual([1, 2, 3, 0, 0, 9, 9])
  })

  it('cannot join when the view before stops short of the tail', () => {
    expect(joinTail(whole, tail({ tailFrom: 5 }))).toBeNull()
  })

  // The two cases the review found, as the sender (src-tauri/src/web.rs) now sends them.
  it('an actor that drops out of those with timelines and comes back', () => {
    const w = view({ seq: 1, timeline: Array(10).fill(1), hitTimeline: hits(10), actors: [actor(7, [1, 2, 3])] })
    // Dropped out: sent whole, empty.
    const out = joinTail(
      w,
      view({ seq: 2, tailFrom: 8, timeline: [1, 1], hitTimeline: hits(2), wholeActors: [7], actors: [actor(7, [])] }),
    )!
    expect(out.actors[0]!.timeline).toEqual([])
    // Back, hitting at point 11: sent whole again.
    const back = [1, 2, 3, 0, 0, 0, 0, 0, 0, 0, 0, 5]
    const r = joinTail(
      out,
      view({
        seq: 3,
        tailFrom: 9,
        timeline: [1, 1, 1],
        hitTimeline: hits(3),
        wholeActors: [7],
        actors: [actor(7, back)],
      }),
    )!
    expect(r.actors[0]!.timeline).toEqual(back)
  })

  it('the first update after a whole view fetched', () => {
    // Fetched with the number of the last update it includes; the sender had actor 7 without a timeline
    // then, so the next update sends it whole.
    const fetched = view({
      seq: 4,
      timeline: Array(12).fill(1),
      hitTimeline: hits(12),
      actors: [actor(7, Array(12).fill(2))],
    })
    const t = view({
      seq: 5,
      tailFrom: 11,
      timeline: [1, 1],
      hitTimeline: hits(2),
      wholeActors: [7],
      actors: [actor(7, Array(13).fill(2))],
    })
    expect(joinTail(fetched, t)!.actors[0]!.timeline).toHaveLength(13)
  })
})

describe('Receiver', () => {
  it('waits for a whole view, then joins the updates kept meanwhile', () => {
    const r = new Receiver()
    const next = tail({ actors: [actor(7, [3])] })
    expect(r.take(next)).toBeNull()
    expect(r.take({ ...next, seq: 7 })).toBeNull()
    // The whole view fetched includes update 5: 6 and 7 are joined onto it.
    expect(r.take(whole)!.seq).toBe(7)
    expect(r.latest!.timeline).toEqual([1, 2, 3])
  })

  it('keeps what it has over a whole view fetched before it', () => {
    const r = new Receiver()
    r.take(whole)
    const six = r.take(tail({ actors: [actor(7, [3])] }))!
    expect(r.take({ ...whole, seq: 4 })).toBe(six)
    expect(r.latest!.seq).toBe(6)
  })

  it('takes the app started again as a new start, even with the same or a smaller fight id', () => {
    const r = new Receiver()
    r.take({ ...whole, stream: 1, id: 5, seq: 90 })
    // Same id, numbers from 1 again: the whole view is taken, not the old one kept.
    const again = { ...whole, stream: 2, id: 5, seq: 3 }
    expect(r.take(again)).toBe(again)
    // A smaller id (fights deleted before the restart).
    const r2 = new Receiver()
    r2.take({ ...whole, stream: 1, id: 9, seq: 40 })
    const t = tail({ stream: 2, id: 4, seq: 2, actors: [actor(7, [3])] })
    expect(r2.take(t), 'a tail of the new run needs its whole view').toBeNull()
    const w = { ...whole, stream: 2, id: 4, seq: 1 }
    expect(r2.take(w)!.seq).toBe(2)
    expect(r2.latest!.id).toBe(4)
  })

  it('keeps what it has over an update it has already joined', () => {
    const r = new Receiver()
    r.take(whole)
    const six = r.take(tail({ actors: [actor(7, [3])] }))!
    expect(r.take(tail({ actors: [actor(7, [3])] }))).toBe(six)
    expect(r.take(tail({ seq: 5, actors: [actor(7, [3])] }))).toBe(six)
  })

  it('drops a whole view of a fight older than the one it has', () => {
    const r = new Receiver()
    r.take({ ...whole, id: 2 })
    expect(r.take(whole)).toBeNull()
    expect(r.latest!.id).toBe(2)
  })
})
