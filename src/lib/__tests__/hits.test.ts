import { describe, expect, it } from 'vitest'
import { biggest, chainBefore, conversionMap, conversionsOf, effectsAt, stacksAt } from '@/lib/hits'
import type { HitLog, HitView } from '@/types'

let seq = 0
const hit = (t: number, amount: number, skill = 1): HitView => ({
  t,
  seq: (seq += 10),
  src: 1,
  dst: 9,
  skill,
  amount,
  crit: false,
  tags: [],
  absorbed: 0,
  calc: null,
})
const early = [hit(1, 10), hit(6, 20), hit(9.5, 30)]
// At 10 s: the stacks reach 25 just before it (seq 35), and it sets them off (the span ends at seq 41).
const big = { ...hit(10, 900, 7), seq: 40 }
const log: HitLog = {
  hits: [...early, big, { ...hit(11, 40), seq: 50 }],
  effects: [
    {
      entity: 9,
      caster: 1,
      key: 50,
      from: 2,
      to: 10,
      fromSeq: 12,
      toSeq: 41,
      before: false,
      stacks: [
        [2, 1, 12],
        [9.5, 24, 31],
        [10, 25, 35],
      ],
    },
    // Another's, of the same name: one row, ours first.
    { entity: 9, caster: 2, key: 51, from: 3, to: null, fromSeq: 15, toSeq: null, before: false, stacks: [[3, 3, 15]] },
    // Put on by the hit itself (after it): not there yet.
    {
      entity: 9,
      caster: 1,
      key: 52,
      from: 10,
      to: null,
      fromSeq: 42,
      toSeq: null,
      before: false,
      stacks: [[10, 1, 42]],
    },
    { entity: 9, caster: 2, key: 60, from: 0, to: 3, fromSeq: 1, toSeq: 16, before: false, stacks: [[0, 1, 1]] },
    { entity: 9, caster: 2, key: 61, from: 0, to: null, fromSeq: 1, toSeq: null, before: false, stacks: [[0, 1, 1]] },
    { entity: 1, caster: 1, key: 70, from: 8, to: null, fromSeq: 25, toSeq: null, before: false, stacks: [[8, 1, 25]] },
  ],
  hasEffects: true,
}
const names: Record<number, string> = {
  50: '計數',
  51: '計數',
  52: '新的',
  60: '舊的',
  61: '內部（不顯示）',
  70: '效果甲',
}
const nameOf = (k: number) => names[k] ?? String(k)

describe('hit causes', () => {
  it('reads the stacks just before an event', () => {
    const e = log.effects[0]!
    expect([stacksAt(e, 13), stacksAt(e, 35), stacksAt(e, 36), stacksAt(e, 1)]).toEqual([1, 24, 25, 1])
  })

  it('lists what was on the target before the hit, one row a name, ours first', () => {
    expect(effectsAt(log, 9, big, new Set([1]), nameOf)).toEqual([
      { key: 50, name: '計數', stacks: 25, count: 2, mine: true, on: 8, endedBy: true },
    ])
    expect(effectsAt(log, 1, big, new Set([1]), nameOf)).toEqual([
      { key: 70, name: '效果甲', stacks: 1, count: 1, mine: true, on: 2, endedBy: false },
    ])
  })

  it('counts what was on before the fight for its first hit (both at place 0)', () => {
    const first: HitView = { ...hit(0, 5), seq: 0 }
    const l: HitLog = {
      hits: [first],
      effects: [
        {
          entity: 9,
          caster: 1,
          key: 70,
          from: -3,
          to: null,
          fromSeq: 0,
          toSeq: null,
          before: true,
          stacks: [[-3, 2, 0]],
        },
      ],
      hasEffects: true,
    }
    expect(effectsAt(l, 9, first, new Set([1]), nameOf)).toEqual([
      { key: 70, name: '效果甲', stacks: 2, count: 1, mine: true, on: 3, endedBy: false },
    ])
    expect(effectsAt({ ...l, effects: [{ ...l.effects[0]!, before: false }] }, 9, first, new Set([1]), nameOf)).toEqual(
      [],
    )
  })

  it('lists what came in the five seconds before, uses first at a time', () => {
    const c = chainBefore(log, big, [
      { t: 9.5, name: '技能甲' },
      { t: 2, name: '太早' },
    ])
    expect(c.map((x) => [x.dt, x.use ?? x.hit!.amount])).toEqual([
      [-4, 20],
      [-0.5, '技能甲'],
      [-0.5, 30],
    ])
  })

  it('finds the biggest hit', () => {
    expect(biggest(log.hits)).toBe(big)
    expect(biggest([])).toBeNull()
  })
})

describe('stacks used up', () => {
  // Hits on target 9 (seq): each raises the stacks just after it; the big one at 20 s finds them dropped by 25.
  const h = (seq: number, t: number, skill: number, amount = 10): HitView => ({
    t,
    seq,
    src: 1,
    dst: 9,
    skill,
    amount,
    crit: false,
    tags: [],
    absorbed: 0,
    calc: null,
  })
  const a = h(10, 1, 1),
    b = h(20, 2, 2),
    c = h(30, 3, 1),
    boom = h(42, 4, 9, 999),
    after = h(60, 9, 1)
  const log: HitLog = {
    hits: [a, b, c, boom, after],
    effects: [
      // a +1, b +8, c +20 → 29; dropped by 25 at seq 41, just before the boom.
      {
        entity: 9,
        caster: 1,
        key: 5,
        from: 1,
        to: null,
        fromSeq: 11,
        toSeq: null,
        before: false,
        stacks: [
          [1, 1, 11],
          [2, 9, 21],
          [3, 29, 31],
          [4, 4, 41],
        ],
      },
      // Someone else's: not ours to count.
      {
        entity: 9,
        caster: 2,
        key: 6,
        from: 1,
        to: null,
        fromSeq: 12,
        toSeq: null,
        before: false,
        stacks: [
          [1, 3, 12],
          [4, 1, 40],
        ],
      },
    ],
    hasEffects: true,
  }
  const mine = new Set([1])

  it('puts the stacks used up down to the hits that put them on, oldest first', () => {
    expect(conversionsOf(log, boom, mine)).toEqual([
      {
        key: 5,
        stacks: 25,
        from: [
          { hit: a, stacks: 1 },
          { hit: b, stacks: 8 },
          { hit: c, stacks: 16 },
        ],
      },
    ])
    expect(conversionsOf(log, after, mine)).toEqual([])
    const m = conversionMap(log, mine)
    expect(m.into.get(c.seq)).toEqual([{ hit: boom, key: 5, stacks: 16 }])
  })

  it('takes an effect gone altogether only on a target that lived on', () => {
    const gone: HitLog = {
      ...log,
      effects: [
        {
          ...log.effects[0]!,
          stacks: [
            [1, 1, 11],
            [2, 9, 21],
            [3, 25, 31],
          ],
          to: 4,
          toSeq: 41,
        },
      ],
    }
    expect(conversionsOf(gone, boom, mine)[0]?.stacks).toBe(25)
    expect(conversionsOf({ ...gone, hits: [a, b, c, boom] }, boom, mine)).toEqual([])
  })
})
