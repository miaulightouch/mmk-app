// Meter updates mostly carry only the end of their timelines (from point `tailFrom` on), to the app's
// window and to other devices alike; the receiver joins each onto the view it has. The sender says which
// actors go whole (`wholeActors`); the others carry the end of their timelines. See src-tauri/src/web.rs.
import type { Tail } from '@/types'

export type { Tail }

/** `t` completed with the start of the timelines from `w`; null when `w` cannot complete it: `t` must
 * be the update right after `w`, of the same fight and chart resolution. */
export function joinTail(w: Tail | null, t: Tail): Tail | null {
  if (t.tailFrom == null) return t
  if (!w || w.stream !== t.stream || w.id !== t.id || w.step !== t.step || w.seq == null || t.seq !== w.seq + 1)
    return null
  const from = t.tailFrom
  const cut = from * t.step
  // The sender reaches back to the last point of the update before, and hits only land from there on:
  // a timeline that stops short of `from` had nothing more until `from`, and one with no new points has
  // none at all.
  const part = <T>(old: T[], tail: T[], empty: () => T) => {
    if (!tail.length) return old
    if (old.length >= from) return old.slice(0, from).concat(tail)
    return old.concat(Array.from({ length: from - old.length }, empty), tail)
  }
  const zero = () => 0
  const noHits = (): [number, number] => [0, 0]
  if (w.timeline.length < from) return null
  const timeline = part(w.timeline, t.timeline, zero)
  const hitTimeline = part(w.hitTimeline, t.hitTimeline, noHits)
  const whole = new Set(t.wholeActors ?? [])
  const before = new Map(w.actors.map((a) => [a.id, a]))
  const actors = []
  for (const a of t.actors) {
    if (whole.has(a.id)) {
      actors.push(a)
      continue
    }
    // Sent as the end of its timeline: the sender had it with a timeline in the update before.
    const o = before.get(a.id)
    if (!o?.timeline.length) return null
    const tl = part(o.timeline, a.timeline, zero)
    const hits = part(o.hitTimeline ?? [], a.hitTimeline ?? [], noHits)
    const casts = (o.casts ?? []).filter((c) => c[0] < cut).concat(a.casts ?? [])
    actors.push({ ...a, timeline: tl, hitTimeline: hits, casts })
  }
  const { tailFrom: _, wholeActors: __, ...rest } = t
  return { ...rest, timeline, hitTimeline, actors }
}

/** The receiving end of a stream of updates: joins each onto the last, and keeps those that cannot be
 * joined until a whole view comes (fetched by the caller when `take` returns null), then joins those
 * after it onto it. */
export class Receiver {
  /** The newest view. */
  latest: Tail | null = null
  private waiting: Tail[] = []

  /** `t` joined onto the updates before it; null when it cannot be, and the whole fight is needed. */
  take(t: Tail): Tail | null {
    // The app started again: nothing we have applies.
    if (this.latest && this.latest.stream !== t.stream) {
      this.latest = null
      this.waiting = []
    }
    const latest = this.latest
    // A whole fight fetched while a newer one started is too late to show.
    if (latest && t.id < latest.id) return null
    const whole = t.tailFrom == null
    const same = latest && t.id === latest.id && t.step === latest.step && t.seq != null && latest.seq != null
    // A whole view fetched while updates after it kept coming, or an update we have: what we have is newer.
    if (same && (whole ? t.seq! < latest.seq! : t.seq! <= latest.seq!)) return latest
    const v = joinTail(latest, t)
    if (!v) {
      this.waiting.push(t)
      if (this.waiting.length > 64) this.waiting.shift()
      return null
    }
    this.latest = v
    if (whole) {
      for (const u of this.waiting.splice(0).sort((a, b) => (a.seq ?? 0) - (b.seq ?? 0))) {
        if (u.seq == null || this.latest.seq == null || u.seq <= this.latest.seq) continue
        const j = joinTail(this.latest, u)
        if (!j) break
        this.latest = j
      }
    } else this.waiting.length = 0
    return this.latest
  }
}
