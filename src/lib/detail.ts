// The live fight's per-skill detail is fetched again as it grows; after the first time, only from the
// last point on (`fight_detail` with `from`, meter/src/view.rs `cut_detail`), and joined
// onto what was fetched before.
import type { TimelineDetail } from '@/types'

/** Where to have the next fetch of `d` start: its last point, which may still grow. */
export function detailFrom(d: TimelineDetail | null): number | undefined {
  if (!d) return undefined
  let last = -1
  for (const a of d.actors) for (const s of a.skills) for (const p of s.points) if (p[0] > last) last = p[0]
  return last < 0 ? undefined : last
}

/** The actors `d` has: the next fetch sends the others whole (those new among the shown, or back). */
export function detailActors(d: TimelineDetail | null): number[] | undefined {
  return d?.actors.map((a) => a.id)
}

/** `u` completed with the points before `u.from` from `old`; null when `old` cannot complete it (other
 * resolution, or what it has before `u.from` is no longer so) and the whole detail is needed. */
export function joinDetail(old: TimelineDetail | null, u: TimelineDetail): TimelineDetail | null {
  if (u.from == null) return u
  if (!old || old.step !== u.step) return null
  const from = u.from
  const had = new Map(
    old.actors.map((a) => [a.id, new Map(a.skills.map((s) => [s.id, s.points.filter((p) => p[0] < from)]))]),
  )
  const actors = []
  for (const a of u.actors) {
    const skills = []
    for (const s of a.skills) {
      const kept = had.get(a.id)?.get(s.id) ?? []
      const [dmg, hits] = s.before ?? [0, 0]
      let d = 0
      let h = 0
      for (const p of kept) {
        d += p[1]
        h += p[2]
      }
      if (d !== dmg || h !== hits) return null
      const { before: _, ...rest } = s
      skills.push({ ...rest, points: kept.concat(s.points) })
    }
    actors.push({ ...a, skills })
  }
  const { from: _, ...rest } = u
  return { ...rest, actors }
}
