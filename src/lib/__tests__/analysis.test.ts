import { describe, expect, it } from 'vitest'
import { best, buildFight, folded, gaps, hitKindRates, perSecond, rotation, skillRows, spanOf, spanSecs, stats, type Naming } from '@/lib/analysis'
import type { ActorView, MeterView, TimelineDetail } from '@/types'

const actor = (id: number, over: Partial<ActorView> = {}): ActorView => ({
  id, name: null, kind: 'player', job: null, npc: null, companion: null, pet: null,
  total: 0, hits: 0, crits: 0, powerful: 0, rapid: 0, double: 0, maxHit: 0, dps: 0, share: 0, active: 0, skills: [], skillsLeftOut: 0, targets: [], targetsLeftOut: 0, hitTimeline: [], timeline: [], casts: [], castsLeftOut: 0,
  ...over,
})
const a1 = actor(1, {
  kind: 'self',
  // Skill 13 shares 10's name (a combo stage); 99 did no damage.
  casts: [[0, 10], [0.5, 13], [3, 10], [4, 99]],
  skills: [
    { id: 10, total: 40, hits: 3, crits: 1, powerful: 0, rapid: 0, double: 0, max: 20 },
    { id: 11, total: 5, hits: 1, crits: 1, powerful: 0, rapid: 0, double: 0, max: 5 },
    { id: 13, total: 1, hits: 1, crits: 0, powerful: 0, rapid: 0, double: 0, max: 1 },
  ],
})
const a2 = actor(2, { skills: [{ id: 20, total: 70, hits: 1, crits: 0, powerful: 0, rapid: 0, double: 0, max: 70 }] })
const view: MeterView = {
  id: 1, start: 0, duration: 6, total: 0, hits: 0, crits: 0, dps: 0, actorCount: 2, step: 1,
  timeline: [], hitTimeline: [], zone: null, breaks: [[2, 5]], breaksLeftOut: 0, personalOnly: false,
  actors: [a1, a2],
}
const detail: TimelineDetail = {
  step: 1,
  actorsLeftOut: 0,
  actors: [
    {
      id: 1,
      skills: [
        { id: 10, total: 40, points: [[0, 10, 1, 0], [1, 20, 1, 1], [5, 10, 1, 0]] },
        { id: 11, total: 5, points: [[1, 5, 1, 1]] },
        { id: 13, total: 1, points: [[0, 1, 1, 0]] },
      ],
    },
    { id: 2, skills: [{ id: 20, total: 70, points: [[3, 70, 1, 0]] }] },
    // Not shown (a pet left out): ignored.
    { id: 3, skills: [{ id: 30, total: 9, points: [[0, 9, 1, 0]] }] },
  ],
}
const naming: Naming = {
  actorName: (a) => `A${a.id}`,
  colorOf: (a) => `c${a.id}`,
  skillName: (id) => (id === 13 ? 's10' : `s${id}`),
  isSelf: (a) => a.kind === 'self',
  other: 'o',
}
const fight = () => buildFight(detail, view, [a1, a2], naming)!

describe('buildFight', () => {
  it('sums each shown actor per point, biggest first', () => {
    const f = fight()
    expect(f.n).toBe(6)
    expect(f.actors.map((w) => w.id)).toEqual([2, 1])
    const me = f.actors[1]!
    expect([...me.dmg]).toEqual([11, 25, 0, 0, 0, 10])
    expect([...me.hits]).toEqual([2, 2, 0, 0, 0, 1])
    expect([...me.crits]).toEqual([0, 2, 0, 0, 0, 0])
    expect([...f.team]).toEqual([11, 25, 0, 70, 0, 10])
    expect(me.self).toBe(true)
    expect(me.maxHit).toBe(20)
    expect(me.maxSkill).toBe('s10')
  })
  it('groups skills by name', () => {
    const me = fight().actors[1]!
    expect(me.skills.map((g) => [g.name, g.ids, g.max])).toEqual([
      ['s10', [10, 13], 20],
      ['s11', [11], 5],
    ])
    expect(me.skills[0]!.points.map((p) => p[0])).toEqual([0, 0, 1, 5])
    // The combo stage half a second later is one use.
    expect(me.uses).toEqual([
      { t: 0, name: 's10' },
      { t: 3, name: 's10' },
      { t: 4, name: 's99' },
    ])
  })
  it('is null with no shown actor in the detail', () => {
    expect(buildFight(detail, view, [actor(7)], naming)).toBeNull()
  })
})

describe('spans', () => {
  it('turns seconds into points', () => {
    const f = { S: 0.5, n: 10, duration: 4.8 }
    expect(spanOf(f, 1, 2)).toEqual([2, 4])
    expect(spanOf(f, 0, 100)).toEqual([0, 10])
    // Never empty.
    expect(spanOf(f, 1, 1)).toEqual([2, 3])
    // The last point counts only as far as the fight went.
    expect(spanSecs(f, [0, 10])).toBeCloseTo(4.8)
    expect(spanSecs(f, [2, 4])).toBe(1)
  })
})

describe('gaps', () => {
  it('finds stretches of at least min points without damage', () => {
    const x = [1, 0, 0, 0, 2, 0, 0, 3, 0, 0, 0]
    expect(gaps(x, [0, x.length], 3)).toEqual([
      [1, 4],
      [8, 11],
    ])
    expect(gaps(x, [0, x.length], 2)).toEqual([
      [1, 4],
      [5, 7],
      [8, 11],
    ])
    // Cut at the span's edges.
    expect(gaps(x, [2, 6], 1)).toEqual([
      [2, 4],
      [5, 6],
    ])
  })
})

describe('best', () => {
  it('finds the k points with the most damage', () => {
    expect(best([1, 5, 5, 1, 9, 0], [0, 6], 2)).toEqual({ at: 1, dmg: 10 })
    expect(best([1, 5, 5, 1, 9, 0], [3, 6], 2)).toEqual({ at: 3, dmg: 10 })
    // A span shorter than k: all of it.
    expect(best([1, 5, 5], [0, 3], 10)).toEqual({ at: 0, dmg: 11 })
    expect(best([0, 0], [0, 2], 1)).toBeNull()
  })
})

describe('stats', () => {
  it('of one actor over the whole fight', () => {
    const f = fight()
    const me = f.actors[1]!
    const s = stats(f, me, [0, f.n], true)
    expect(s.dmg).toBe(46)
    expect(s.dps).toBeCloseTo(46 / 6)
    expect(s.share).toBeCloseTo(46 / 116)
    expect([s.rank, s.of]).toEqual([2, 2])
    expect(s.crit).toBeCloseTo(2 / 5)
    expect(s.maxHit).toBe(20)
    // 2..5 had no damage: one gap of 3 seconds.
    expect(s.gaps).toEqual([[2, 5]])
    expect(s.gapSecs).toBe(3)
    expect(s.gapShare).toBeCloseTo(0.5)
    expect(s.best).toEqual({ from: 0, secs: 6, dps: 46 / 6 })
  })
  it('of our whole side over a span, without the biggest hit', () => {
    const f = fight()
    const s = stats(f, null, [3, 5], false)
    expect(s.dmg).toBe(70)
    expect(s.dps).toBe(35)
    expect(s.share).toBe(1)
    expect(s.maxHit).toBeNull()
  })
})

describe('our whole side', () => {
  it('counts everyone from the view, also actors it left out of the list', () => {
    // A third actor (not sent) did 9 at 0 and 5 at 4.
    const v: MeterView = { ...view, actorCount: 3, timeline: [20, 25, 0, 70, 5, 10], hitTimeline: [[3, 0], [2, 2], [0, 0], [1, 0], [1, 1], [1, 0]] }
    const f = buildFight(detail, v, [a1, a2], naming)!
    expect([...f.team]).toEqual([20, 25, 0, 70, 5, 10])
    expect(f.count).toBe(3)
    const s = stats(f, null, [0, f.n], true)
    expect(s.dmg).toBe(130)
    expect(s.hits).toBe(8)
    expect(s.crit).toBeCloseTo(3 / 8)
    expect(s.of).toBe(3)
    // A player's share is of everyone's damage.
    expect(stats(f, f.actors[1]!, [0, f.n], true).share).toBeCloseTo(46 / 130)
  })
})

describe('skillRows', () => {
  it('lists one actor`s skills in a span with uses', () => {
    const f = fight()
    const me = f.actors[1]!
    const rows = skillRows(f, me, [0, 2], false)
    expect(rows.map((r) => [r.name, r.dmg, r.hits, r.uses, r.max])).toEqual([
      ['s10', 31, 3, 1, null],
      ['s11', 5, 1, 0, null],
    ])
    expect(rows[0]!.share).toBeCloseTo(31 / 36)
    expect(rows[0]!.crit).toBeCloseTo(1 / 3)
  })
  it('lists everyone`s skills, each with its owner', () => {
    const f = fight()
    const rows = skillRows(f, null, [0, f.n], true)
    expect(rows.map((r) => [r.key, r.color, r.uses, r.max])).toEqual([
      ['2:s20', 'c2', null, 70],
      ['1:s10', 'c1', 2, 20],
      ['1:s11', 'c1', 0, 5],
    ])
  })
})

describe('rotation', () => {
  it('gives a lane per skill used, damage order first', () => {
    expect(rotation(fight().actors[1]!)).toEqual([
      { name: 's10', ids: [10, 13], times: [0, 3] },
      { name: 's99', ids: [], times: [4] },
    ])
  })
})

describe('perSecond', () => {
  it('averages around each point', () => {
    expect([...perSecond([0, 3, 0, 3], 4, 1, 1)]).toEqual([0, 3, 0, 3])
    expect([...perSecond([0, 3, 0, 3], 4, 1, 3)]).toEqual([1.5, 1, 2, 1.5])
    expect([...perSecond([2, 2], 2, 0.5, 1)]).toEqual([4, 4])
  })
})

describe('pets in their owners', () => {
  const pet = actor(3, { kind: 'pet', pet: [7, 1], skills: [{ id: 30, total: 9, hits: 1, crits: 0, powerful: 0, rapid: 0, double: 0, max: 9 }] })
  const f = () => buildFight(detail, { ...view, actors: [a1, a2, pet] }, [a1, a2, pet], naming)!

  it('adds a pet to its owner, keeping whose each skill is', () => {
    const list = folded(f(), true)
    expect(list.map((w) => w.id)).toEqual([2, 1])
    const me = list.find((w) => w.id === 1)!
    expect([...me.dmg]).toEqual([20, 25, 0, 0, 0, 10])
    // The pet never crit: its hits are left out of the rate.
    expect([...me.hits]).toEqual([2, 2, 0, 0, 0, 1])
    expect(me.parts!.map((w) => w.id)).toEqual([1, 3])
    const rows = skillRows(f(), me, [0, 6], true)
    expect(rows.map((r) => [r.name, r.owner])).toEqual([['s10', 'A1'], ['s30', 'A3'], ['s11', 'A1']])
  })

  it('ranks and names the biggest hit of one with pets as one', () => {
    const me = folded(f(), true).find((w) => w.id === 1)!
    const s = stats(f(), me, [0, 6], true)
    expect(s.dmg).toBe(55)
    expect(s.rank).toBe(2)
    expect([s.maxHit, s.maxWho]).toEqual([20, ''])
  })

  it('lists pets on their own when not folded', () => {
    expect(folded(f(), false).map((w) => w.id)).toEqual([2, 1, 3])
  })
})

describe('hitKindRates', () => {
  it('shares players\' flagged hits over their own hits, pets left out', () => {
    const p1 = actor(1, { kind: 'self', hits: 10, powerful: 5, rapid: 2, double: 1 })
    const p2 = actor(2, { hits: 30, powerful: 15, rapid: 6, double: 0 })
    const pet = actor(3, { kind: 'pet', hits: 100 })
    expect(hitKindRates([p1, p2, pet])).toEqual({ powerful: 0.5, rapid: 0.2, double: 0.025 })
  })
  it('is null where no player hit', () => {
    expect(hitKindRates([actor(3, { kind: 'pet', hits: 5 })])).toBeNull()
    expect(hitKindRates([])).toBeNull()
  })
})
