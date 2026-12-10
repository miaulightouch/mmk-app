// Why one hit did what it did: what was on its target and on whoever made it then, and what came just before
// it. Plain functions of a fight's hit log (backend `fight_hits`).
import type { EffectSpan, HitLog, HitView } from '@/types'

/** Seconds before a hit looked at. */
export const BEFORE_SECS = 5
/** Most of what came before a hit listed. */
export const CHAIN_MOST = 12

/** Effects of one name on someone at a hit (several put on by several, say). */
export interface EffectAt {
  key: number
  name: string
  /** Stacks then: of one we put on, if any; else the most. */
  stacks: number
  /** How many were on, and whether we (the player or their pets) put one on. */
  count: number
  mine: boolean
  /** Seconds the longest had been on, and whether one went off within a second after the hit. */
  on: number
  endedBy: boolean
}

/** Stacks of `e` just before the event `seq` (a hit at the same time as a change sees what was before it). */
export function stacksAt(e: EffectSpan, seq: number): number {
  let n = e.stacks[0]?.[1] ?? 0
  for (const [, k, at] of e.stacks) {
    if (at >= seq) break
    n = k
  }
  return n
}

/** Names of effects the game does not show (kept out). */
const HIDDEN = '不顯示'

/** Effects on `entity` when `hit` came (on before it, not yet off), one per name: ours first, then by stacks. */
export function effectsAt(
  log: HitLog,
  entity: number,
  hit: HitView,
  mine: Set<number>,
  nameOf: (key: number) => string,
): EffectAt[] {
  const by = new Map<string, EffectAt>()
  for (const e of log.effects) {
    if (e.entity !== entity || (e.fromSeq >= hit.seq && !e.before) || (e.toSeq !== null && e.toSeq <= hit.seq)) continue
    const name = nameOf(e.key)
    if (name.includes(HIDDEN)) continue
    const ours = mine.has(e.caster)
    const n = stacksAt(e, hit.seq)
    const endedBy = e.to !== null && e.to - hit.t <= 1
    const g = by.get(name)
    if (!g) {
      by.set(name, { key: e.key, name, stacks: n, count: 1, mine: ours, on: hit.t - e.from, endedBy })
      continue
    }
    g.stacks = ours && !g.mine ? n : ours === g.mine ? Math.max(g.stacks, n) : g.stacks
    g.mine ||= ours
    g.count++
    g.on = Math.max(g.on, hit.t - e.from)
    g.endedBy ||= endedBy
  }
  return [...by.values()].sort(
    (a, b) => Number(b.mine) - Number(a.mine) || b.stacks - a.stacks || a.name.localeCompare(b.name),
  )
}

/** One thing before a hit: a hit of `who` (on any target) or one of their skill uses. */
export type ChainItem = { dt: number; hit: HitView; use?: undefined } | { dt: number; use: string; hit?: undefined }

/** What `who` did within BEFORE_SECS before `hit`, latest last: hits and (from `uses`) skill uses. */
export function chainBefore(log: HitLog, hit: HitView, uses: { t: number; name: string }[]): ChainItem[] {
  const from = hit.t - BEFORE_SECS
  const out: ChainItem[] = []
  for (const h of log.hits) if (h.seq < hit.seq && h.t >= from) out.push({ dt: h.t - hit.t, hit: h })
  for (const u of uses) if (u.t >= from && u.t <= hit.t) out.push({ dt: u.t - hit.t, use: u.name })
  // Uses before the hits at the same time (a use comes first).
  out.sort((a, b) => a.dt - b.dt || (a.use ? -1 : 0) - (b.use ? -1 : 0))
  return out.slice(-CHAIN_MOST)
}

/** The biggest hit, or null with none. */
export const biggest = (hits: HitView[]): HitView | null =>
  hits.reduce<HitView | null>((m, h) => (!m || h.amount > m.amount ? h : m), null)

/** Stacks a hit used up, and the hits that had put them on. */
export interface Conversion {
  key: number
  /** Stacks it used up, and how many of them came from hits looked at (the rest: put on before any of them). */
  stacks: number
  from: { hit: HitView; stacks: number }[]
}

/** Most seconds between a drop in stacks and the hit that set it off. */
const SAME_TIME = 0.05
/** An effect gone altogether counts as used up only with this many stacks, and with the target still there this long
 * after (all of a dying target's effects go just before the hit that kills it). */
const GONE_MIN = 2
const ALIVE_AFTER = 0.3

/**
 * Stacks of our effects on a hit's target that the hit used up: ones that fell after our hit before it on that
 * target, at the hit's own time (or went off altogether, several at once, on a target that lived on). Each rise in
 * stacks is put down to our last hit on the target before it (the game raises them right after the hit); those used
 * up are taken oldest first.
 */
export function conversionsOf(log: HitLog, hit: HitView, mine: Set<number>): Conversion[] {
  const onTarget = log.hits.filter((h) => h.dst === hit.dst)
  const before = (seq: number) => {
    let last: HitView | null = null
    for (const h of onTarget) {
      if (h.seq >= seq) break
      last = h
    }
    return last
  }
  const last = onTarget.at(-1)
  const alive = (t: number) => !!last && last.t > t + ALIVE_AFTER
  const prev = before(hit.seq)
  const after = prev ? prev.seq : -Infinity
  const out: Conversion[] = []
  for (const e of log.effects) {
    if (
      e.entity !== hit.dst ||
      !mine.has(e.caster) ||
      (e.fromSeq >= hit.seq && !e.before) ||
      (e.toSeq !== null && e.toSeq <= after)
    )
      continue
    // Who put on what is still there: oldest first.
    const queue: { hit: HitView | null; stacks: number }[] = []
    const take = (n: number) => {
      const got: { hit: HitView | null; stacks: number }[] = []
      while (n > 0 && queue.length) {
        const q = queue[0]!
        const k = Math.min(n, q.stacks)
        got.push({ hit: q.hit, stacks: k })
        q.stacks -= k
        n -= k
        if (!q.stacks) queue.shift()
      }
      return got
    }
    let had = 0
    let used: { hit: HitView | null; stacks: number }[] | null = null
    for (const [t, n, seq] of e.stacks) {
      if (seq >= hit.seq) break
      if (n > had) queue.push({ hit: before(seq), stacks: n - had })
      else if (n < had) {
        const got = take(had - n)
        if (seq > after && hit.t - t <= SAME_TIME) used = got
      }
      had = n
    }
    // Gone altogether just before the hit.
    if (
      !used &&
      had >= GONE_MIN &&
      e.toSeq !== null &&
      e.toSeq > after &&
      e.toSeq < hit.seq &&
      e.to !== null &&
      hit.t - e.to <= SAME_TIME &&
      alive(e.to)
    )
      used = take(had)
    if (!used?.length) continue
    const by = new Map<HitView | null, number>()
    for (const u of used) by.set(u.hit, (by.get(u.hit) ?? 0) + u.stacks)
    out.push({
      key: e.key,
      stacks: used.reduce((s, u) => s + u.stacks, 0),
      from: [...by].flatMap(([h, stacks]) => (h ? [{ hit: h, stacks }] : [])),
    })
  }
  return out
}

/** Every hit's conversions (by its `seq`), and for each hit that put on stacks used up later, where they went. */
export function conversionMap(log: HitLog, mine: Set<number>) {
  const of = new Map<number, Conversion[]>()
  const into = new Map<number, { hit: HitView; key: number; stacks: number }[]>()
  if (!log.hasEffects) return { of, into }
  for (const h of log.hits) {
    const c = conversionsOf(log, h, mine)
    if (!c.length) continue
    of.set(h.seq, c)
    for (const x of c)
      for (const f of x.from) {
        const l = into.get(f.hit.seq) ?? []
        l.push({ hit: h, key: x.key, stacks: f.stacks })
        into.set(f.hit.seq, l)
      }
  }
  return { of, into }
}
