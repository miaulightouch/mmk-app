import { describe, expect, it } from 'vitest'
import { detailActors, detailFrom, joinDetail } from '@/lib/detail'
import type { TimelineDetail } from '@/types'

type P = [number, number, number, number]
const detail = (skills: Record<number, P[]>, o: Partial<TimelineDetail> = {}): TimelineDetail => ({
  step: 1,
  actors: [{ id: 1, skills: Object.entries(skills).map(([id, points]) => ({ id: +id, total: 0, points })) }],
  ...o,
})
/** As `cut_detail` sends it: points from `from` on, with the sums before it. */
const cut = (from: number, skills: Record<number, [P[], [number, number]]>): TimelineDetail => ({
  step: 1,
  from,
  actors: [
    { id: 1, skills: Object.entries(skills).map(([id, [points, before]]) => ({ id: +id, total: 0, points, before })) },
  ],
})

const old = detail({
  7: [
    [0, 3, 2, 0],
    [2, 4, 1, 1],
  ],
  8: [[1, 5, 1, 0]],
})

describe('incremental detail', () => {
  it('starts the next fetch at the last point', () => {
    expect(detailFrom(old)).toBe(2)
    expect(detailFrom(null)).toBeUndefined()
    expect(detailFrom(detail({}))).toBeUndefined()
  })

  it('joins the new points onto those before', () => {
    const r = joinDetail(
      old,
      cut(2, {
        7: [
          [
            [2, 6, 2, 1],
            [3, 1, 1, 0],
          ],
          [3, 2],
        ],
        8: [[], [5, 1]],
        9: [[[3, 2, 1, 0]], [0, 0]],
      }),
    )!
    expect(r.from).toBeUndefined()
    expect(r.actors[0]!.skills.map((s) => [s.id, s.points, 'before' in s])).toEqual([
      [
        7,
        [
          [0, 3, 2, 0],
          [2, 6, 2, 1],
          [3, 1, 1, 0],
        ],
        false,
      ],
      [8, [[1, 5, 1, 0]], false],
      [9, [[3, 2, 1, 0]], false],
    ])
  })

  it('takes whole an actor it did not have, sent whole', () => {
    expect(detailActors(old)).toEqual([1])
    const u = cut(2, { 7: [[], [3, 2]], 8: [[], [5, 1]] })
    u.actors.push({
      id: 2,
      skills: [
        {
          id: 7,
          total: 0,
          points: [
            [0, 4, 1, 0],
            [3, 1, 1, 0],
          ],
        },
      ],
    })
    expect(joinDetail(old, u)!.actors[1]).toEqual(u.actors[1])
  })

  it('passes a whole detail through', () => {
    const w = detail({ 7: [[0, 1, 1, 0]] })
    expect(joinDetail(null, w)).toBe(w)
  })

  it('needs the whole detail when what it has before the cut changed', () => {
    // Damage moved to another skill after the fact.
    expect(joinDetail(old, cut(2, { 7: [[], [1, 2]], 8: [[], [7, 1]] }))).toBeNull()
    // An actor (or skill) it has nothing of, with points before the cut.
    expect(joinDetail(old, cut(2, { 7: [[], [3, 2]], 8: [[], [5, 1]], 9: [[], [4, 1]] }))).toBeNull()
    // Another resolution, or nothing to join onto.
    expect(joinDetail({ ...old, step: 0.5 }, cut(2, { 7: [[], [3, 2]] }))).toBeNull()
    expect(joinDetail(null, cut(2, { 7: [[], [3, 2]] }))).toBeNull()
  })
})
