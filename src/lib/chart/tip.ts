// What a chart's tooltip shows (drawn by components/chart/ChartTip.vue), and the one for skill-use lanes.
import { at } from '@/lib/series'

export interface TipRow {
  color: string
  name: string
  value: string
  /** Shown after the value, dimmed. */
  sub?: string
}

export interface TipCast {
  color: string
  name: string
  count: number
}

export interface Tip {
  /** CSS px from the plot's left edge. */
  left: number
  time: string
  /** After the time. */
  total?: string
  rows: TipRow[]
  /** Rows left out. */
  more?: number
  casts: TipCast[]
  /** Targets broken. */
  breaks: string[]
}

export interface Lane {
  color: string
  /** Skill uses, seconds since the start. */
  uses: { t: number; name: string }[]
  /** Shown after each skill's name (whose lane it is), if set. */
  owner?: string
}

/** Skill uses within `r` px of `x`: one line per lane and skill, with the time span covered. */
export function laneTip(lanes: Lane[], X: (t: number) => number, x: number, r: number, step: number): Tip | null {
  const casts: TipCast[] = []
  let t0 = Infinity,
    t1 = -Infinity
  for (const lane of lanes) {
    const seen = new Map<string, TipCast>()
    for (const { t, name } of lane.uses) {
      if (Math.abs(X(t) - x) > r) continue
      t0 = Math.min(t0, t)
      t1 = Math.max(t1, t)
      const c = seen.get(name)
      if (c) c.count++
      else {
        const nc = { color: lane.color, name: lane.owner ? `${name}｜${lane.owner}` : name, count: 1 }
        seen.set(name, nc)
        casts.push(nc)
      }
    }
  }
  if (!casts.length) return null
  const a = at(t0, step),
    b = at(t1, step)
  return { left: x, time: a === b ? a : `${a}–${b}`, rows: [], casts, breaks: [] }
}
