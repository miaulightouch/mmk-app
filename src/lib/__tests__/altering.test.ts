import { describe, expect, it } from 'vitest'
import { clock, facilities, percent } from '@/lib/altering'
import type { AlterStationState } from '@/types'

/** Works of `secs` each, one after another from `start`. */
function works(start: number, secs: number[], item = 1) {
  let at = start
  return secs.map((s) => {
    const w = { item, start: at, end: at + s }
    at += s
    return w
  })
}

// A leather queue as a recording told it: six works, started 90,667 s before the packet came (at 1000).
const now = 1000
const leather = works(now - 90_667.3, [28_800, 28_800, 22_800, 22_800, 22_800, 3_900])
const state: AlterStationState = {
  queues: [
    { facility: 'food', works: [] },
    { facility: 'leather', works: leather },
    { facility: 'metal', works: works(now - 100, [60, 60]) },
  ],
}
const names = { alteringItems: { 1: { name: '高級皮革+', icon: 'altered_leather_leatherfinep' } } }

describe('altering', () => {
  it('reads how far each work is as the game shows it', () => {
    const { busy, idle } = facilities(state, names, now)
    expect(busy.map((f) => f.facility)).toEqual(['metal', 'leather'])
    expect(idle).toEqual(['food'])
    // All six, in the game's order, those not told as empty.
    const all = facilities(state, names, now).all
    expect(all.map((f) => [f.facility, f.works.length])).toEqual([
      ['metal', 2],
      ['wood', 0],
      ['cloth', 0],
      ['leather', 6],
      ['medicine', 0],
      ['food', 0],
    ])
    const l = busy[1]!
    expect(l.works.map(percent)).toEqual([100, 100, 100, 45, 0, 0])
    expect(l.done).toBe(3)
    expect(l.works[3]!.name).toBe('高級皮革+')
    // Four minutes later the game showed 46%.
    expect(facilities(state, names, now + 243).busy[1]!.works.map(percent)[3]).toBe(46)
  })

  it('counts the time left of each work and of the facility', () => {
    const l = facilities(state, names, now).busy[1]!
    expect(l.works[3]!.left).toBeCloseTo(22_800 - 10_267.3, 1)
    expect(l.left).toBeCloseTo(129_900 - 90_667.3, 1)
    const m = facilities(state, names, now).busy[0]!
    expect([m.done, m.left]).toEqual([1, 20])
    expect(facilities(state, names, now + 100).busy[0]!.left).toBe(0)
  })

  it('marks only the work being made, and gives each its own length', () => {
    const l = facilities(state, names, now).busy[1]!
    expect(l.works.map((w) => w.making)).toEqual([false, false, false, true, false, false])
    expect(l.works.map((w) => w.duration)).toEqual([28_800, 28_800, 22_800, 22_800, 22_800, 3_900])
    // A work waiting its turn keeps its own length as time passes.
    expect(facilities(state, names, now + 500).busy[1]!.works[5]!.duration).toBe(3_900)
  })

  it('shows 100% only once done, and a name not known as empty', () => {
    const one: AlterStationState = { queues: [{ facility: 'wood', works: works(0, [100], 9) }] }
    const w = (t: number) => facilities(one, names, t).busy[0]!.works[0]!
    expect([percent(w(99.9)), percent(w(100))]).toEqual([99, 100])
    expect([w(50).name, w(50).icon]).toEqual(['', ''])
  })

  it('writes the time left as hours, minutes and seconds', () => {
    expect([clock(0), clock(59.2), clock(3600), clock(39_232.7)]).toEqual(['0:00:00', '0:01:00', '1:00:00', '10:53:53'])
  })
})
