// The fight analysis's numbers: each actor's damage per point, the time it did no damage, its best
// stretch, and its skills over any span of the fight; and the skill uses for the rotation lanes.
// Plain functions of their inputs.
import { skillUses } from '@/lib/series'
import { t } from '@/lib/i18n'
import type { ActorKind, ActorView, MeterView, TimelineDetail } from '@/types'

/** Shortest stretch without damage counted as a gap, seconds. */
export const GAP_SECS = 3
/** Lines the DPS chart draws: for our whole side the players doing the most; at most so many compared. */
export const TEAM_LINES = 5
/** Length of the best stretch, seconds. */
export const BEST_SECS = 10

/** Points of one skill name: stages of a combo have ids of their own but one name. */
export interface SkillSeries {
  name: string
  /** Its skill ids, for icon and slot. */
  ids: number[]
  /** (point index, damage, hits, critical hits), sorted by index; a point may repeat. */
  points: [number, number, number, number][]
  /** Biggest hit over the whole fight. */
  max: number
}

export interface Who {
  id: number
  /** The actor as the view sends it (for its job's icon, its kind). */
  actor: ActorView
  name: string
  color: string
  self: boolean
  kind: ActorKind
  /** Job name (players), when known. */
  job: string
  /** A pet's owner. */
  owner: number | null
  dmg: Float64Array
  hits: Uint32Array
  crits: Uint32Array
  skills: SkillSeries[]
  /** Skill uses (combo stages merged); empty when the backend did not send them. */
  uses: { t: number; name: string }[]
  /** Biggest hit over the whole fight, and its skill. */
  maxHit: number
  maxSkill: string
  /** One made of several (an owner with its pets, see `withPets`): those it is made of. */
  parts?: Who[]
}

export interface Fight {
  /** Seconds per point, and points. */
  S: number
  n: number
  duration: number
  /** Biggest damage first. */
  actors: Who[]
  /** Our whole side's damage, hits and critical hits per point: everyone, also those the view leaves out
   * (it sends at most so many actors). */
  team: Float64Array
  teamHits: Float64Array
  teamCrits: Float64Array
  /** Everyone on our side. */
  count: number
  breaks: [number, number | null][]
}

export interface Naming {
  actorName(a: ActorView): string
  colorOf(a: ActorView): string
  skillName(id: number): string
  isSelf(a: ActorView): boolean
  jobName?(a: ActorView): string | undefined
  other: string
}

/** Each actor in `shown` (those the meter lists) with detail in `d`. */
export function buildFight(d: TimelineDetail, v: MeterView, shown: ActorView[], k: Naming): Fight | null {
  const S = d.step || 1
  let n = Math.ceil(v.duration / S - 1e-9)
  for (const a of d.actors) for (const s of a.skills) for (const p of s.points) n = Math.max(n, p[0] + 1)
  const byId = new Map(d.actors.map((a) => [a.id, a]))
  const team = new Float64Array(n)
  const actors: Who[] = []
  for (const a of shown) {
    const s = byId.get(a.id)
    if (!s) continue
    const dmg = new Float64Array(n),
      hits = new Uint32Array(n),
      crits = new Uint32Array(n)
    const groups = new Map<string, SkillSeries & { total: number }>()
    const maxOf = new Map(a.skills.map((x) => [x.id, x.max]))
    for (const sk of s.skills) {
      const name = k.skillName(sk.id)
      let g = groups.get(name)
      if (!g) groups.set(name, (g = { name, ids: [], points: [], max: 0, total: 0 }))
      g.ids.push(sk.id)
      g.total += sk.total
      g.max = Math.max(g.max, maxOf.get(sk.id) ?? 0)
      for (const p of sk.points) {
        g.points.push(p)
        dmg[p[0]] = dmg[p[0]]! + p[1]
        hits[p[0]] = hits[p[0]]! + p[2]
        crits[p[0]] = crits[p[0]]! + p[3]
        team[p[0]] = team[p[0]]! + p[1]
      }
    }
    const skills = [...groups.values()].sort((x, y) => y.total - x.total)
    for (const g of skills) g.points.sort((x, y) => x[0] - y[0])
    let maxHit = 0,
      maxSkill = ''
    for (const x of a.skills)
      if (x.max > maxHit) {
        maxHit = x.max
        maxSkill = k.skillName(x.id)
      }
    actors.push({
      id: a.id,
      actor: a,
      name: k.actorName(a),
      color: k.colorOf(a),
      self: k.isSelf(a),
      kind: a.kind,
      job: a.kind === 'self' || a.kind === 'player' ? (k.jobName?.(a) ?? '') : '',
      owner: a.kind === 'pet' ? (a.pet?.[1] ?? null) : null,
      dmg,
      hits,
      crits,
      skills: skills.map(({ total: _, ...g }) => g),
      uses: skillUses(a.casts ?? [], k.skillName),
      maxHit,
      maxSkill,
    })
  }
  if (!actors.length) return null
  const sum = (w: Who) => w.dmg.reduce((t, x) => t + x, 0)
  const totals = new Map(actors.map((w) => [w.id, sum(w)]))
  actors.sort((x, y) => totals.get(y.id)! - totals.get(x.id)!)
  // Our whole side from the view's own timeline when it has the same points (it counts everyone); else the sum of those here.
  const teamHits = new Float64Array(n),
    teamCrits = new Float64Array(n)
  const own = Math.abs((v.step || 1) - S) < 1e-9 && v.timeline.length > 0
  if (own) {
    team.fill(0)
    v.timeline.forEach((x, i) => i < n && (team[i] = x))
    v.hitTimeline.forEach(([h, c], i) => {
      if (i >= n) return
      teamHits[i] = h
      teamCrits[i] = c
    })
  } else
    for (const w of actors)
      for (let i = 0; i < n; i++) {
        teamHits[i] = teamHits[i]! + w.hits[i]!
        teamCrits[i] = teamCrits[i]! + w.crits[i]!
      }
  return {
    S,
    n,
    duration: Math.max(v.duration, S),
    actors,
    team,
    teamHits,
    teamCrits,
    count: Math.max(v.actorCount, actors.length),
    breaks: v.breaks ?? [],
  }
}

/** Pets of each actor in the fight, biggest first (an owner not in it has none). */
export function petsOf(f: Fight): Map<number, Who[]> {
  const ids = new Set(f.actors.map((w) => w.id))
  const out = new Map<number, Who[]>()
  for (const w of f.actors)
    if (w.owner !== null && ids.has(w.owner)) {
      const l = out.get(w.owner)
      if (l) l.push(w)
      else out.set(w.owner, [w])
    }
  return out
}

/** `w` with its `pets`' damage added: the numbers of both, the skills listed by whose they are (`parts`). */
export function withPets(w: Who, pets: Who[]): Who {
  if (!pets.length) return w
  const parts = [w, ...pets]
  const n = w.dmg.length
  const dmg = new Float64Array(n),
    hits = new Uint32Array(n),
    crits = new Uint32Array(n)
  for (const p of parts) {
    // A pet's hits that never crit tell nothing of critical hits (they come with none): left out of the rate.
    const rated = p === w || p.crits.some((c) => c > 0)
    for (let i = 0; i < n; i++) {
      dmg[i] = dmg[i]! + p.dmg[i]!
      if (!rated) continue
      hits[i] = hits[i]! + p.hits[i]!
      crits[i] = crits[i]! + p.crits[i]!
    }
  }
  const top = parts.reduce((m, p) => (p.maxHit > m.maxHit ? p : m), w)
  return { ...w, dmg, hits, crits, maxHit: top.maxHit, maxSkill: top.maxSkill, parts }
}

/** The fight's actors, with pets in their owners (`withPets`) when `fold`. */
export function folded(f: Fight, fold: boolean): Who[] {
  if (!fold) return f.actors
  const pets = petsOf(f)
  const ids = new Set(f.actors.map((w) => w.id))
  return f.actors.filter((w) => w.owner === null || !ids.has(w.owner)).map((w) => withPets(w, pets.get(w.id) ?? []))
}

/** Who our whole side is, e.g. "19 人＋11 召喚物": players (also those the view left out), pets, others. */
export function sideText(f: Fight): string {
  const players = f.actors.filter((w) => w.kind === 'self' || w.kind === 'player').length + Math.max(0, f.count - f.actors.length)
  const pets = f.actors.filter((w) => w.kind === 'pet').length
  const rest = f.actors.length - players - pets + Math.max(0, f.count - f.actors.length)
  return t('common.peopleN', { n: players }) + (pets ? t('analysis.plusSummons', { n: pets }) : '') + (rest ? t('analysis.plusNpcs', { n: rest }) : '')
}

/** A span of the fight as points [a, z). */
export type Span = readonly [number, number]

/** The points within seconds `from`..`to`. */
export const spanOf = (f: Pick<Fight, 'S' | 'n'>, from: number, to: number): Span => [
  Math.max(0, Math.floor(from / f.S + 1e-9)),
  Math.min(f.n, Math.max(Math.floor(from / f.S + 1e-9) + 1, Math.ceil(to / f.S - 1e-9))),
]

/** Seconds a span covers; the fight's last point only as far as the fight went. */
export const spanSecs = (f: Pick<Fight, 'S' | 'n' | 'duration'>, [a, z]: Span) =>
  Math.max(f.S, Math.min(z * f.S, f.duration) - a * f.S)

/** The sum of `x` over a span. */
export const total = (x: ArrayLike<number>, [a, z]: Span) => {
  let s = 0
  for (let i = a; i < z; i++) s += x[i]!
  return s
}

/** Stretches of at least `min` points with no damage within `span`, as [a, z). */
export function gaps(dmg: ArrayLike<number>, span: Span, min: number): Span[] {
  const out: Span[] = []
  let start = -1
  for (let i = span[0]; i <= span[1]; i++) {
    const quiet = i < span[1] && !(dmg[i]! > 0)
    if (quiet && start < 0) start = i
    else if (!quiet && start >= 0) {
      if (i - start >= min) out.push([start, i])
      start = -1
    }
  }
  return out
}

/** The `k` consecutive points within `span` with the most damage: their first point and damage. */
export function best(dmg: ArrayLike<number>, span: Span, k: number): { at: number; dmg: number } | null {
  const [a, z] = span
  if (z - a < 1) return null
  k = Math.min(k, z - a)
  let sum = 0
  for (let i = a; i < a + k; i++) sum += dmg[i]!
  let top = sum,
    at = a
  for (let i = a + k; i < z; i++) {
    sum += dmg[i]! - dmg[i - k]!
    if (sum > top) {
      top = sum
      at = i - k + 1
    }
  }
  return top > 0 ? { at, dmg: top } : null
}

export interface Stats {
  dmg: number
  dps: number
  /** Of our whole side's damage in the span, and place among it (1 = most). */
  share: number
  rank: number
  of: number
  crit: number
  hits: number
  /** Share of hits with the 強擊, the 連擊 and the 追擊 flag; whole fight only (not known per point), else null. */
  powerful: number | null
  rapid: number | null
  double: number | null
  /** Whole fight only (not known per point). */
  maxHit: number | null
  maxSkill: string
  /** Whose it was, for our whole side. */
  maxWho: string
  /** Best BEST_SECS seconds: start, seconds, DPS. */
  best: { from: number; secs: number; dps: number } | null
  /** Gaps of at least GAP_SECS: how many, seconds and part of the span. */
  gaps: Span[]
  gapSecs: number
  gapShare: number
}

/** Shares of hits with the 強擊, 連擊 and 追擊 flag among the players' own hits in `actors` (pets and companions carry
 * no such flags, so they are left out); null where no player hit. */
export function hitKindRates(actors: ActorView[]): { powerful: number; rapid: number; double: number } | null {
  const rated = actors.filter((a) => a.kind === 'self' || a.kind === 'player')
  const hits = rated.reduce((t, a) => t + a.hits, 0)
  if (!hits) return null
  const share = (n: (a: ActorView) => number) => rated.reduce((t, a) => t + n(a), 0) / hits
  return { powerful: share((a) => a.powerful), rapid: share((a) => a.rapid), double: share((a) => a.double) }
}

/** Numbers of one actor, or of our whole side (null), over `span`; its place among `peers` (as listed: with
 * pets in their owners or not) and those the view left out. */
export function stats(f: Fight, who: Who | null, span: Span, whole: boolean, peers: Who[] = f.actors): Stats {
  const secs = spanSecs(f, span)
  const teamDmg = total(f.team, span)
  const dmgOf = (w: Who) => total(w.dmg, span)
  const dmg = who ? dmgOf(who) : teamDmg
  const series = who ? who.dmg : f.team
  const hits = total(who ? who.hits : f.teamHits, span)
  const crits = total(who ? who.crits : f.teamCrits, span)
  const rank = who ? 1 + peers.filter((w) => w.id !== who.id && !who.parts?.includes(w) && dmgOf(w) > dmg).length : 0
  const k = Math.max(1, Math.round(BEST_SECS / f.S))
  const b = best(series, span, k)
  const g = gaps(series, span, Math.max(1, Math.round(GAP_SECS / f.S)))
  const gapSecs = g.reduce((s, [a, z]) => s + spanSecs(f, [a, z]), 0)
  let maxHit: number | null = null,
    maxSkill = '',
    maxWho = ''
  if (whole)
    for (const w of who ? (who.parts ?? [who]) : f.actors)
      if (w.maxHit > (maxHit ?? 0)) {
        maxHit = w.maxHit
        maxSkill = w.maxSkill
        // Whose: for our whole side, and a pet's of a player with them.
        maxWho = who?.id === w.id ? '' : w.name
      }
  const kinds = whole ? hitKindRates(who ? [who.actor] : f.actors.map((w) => w.actor)) : null
  return {
    dmg,
    dps: dmg / secs,
    share: teamDmg ? dmg / teamDmg : 0,
    rank,
    of: peers.length + Math.max(0, f.count - f.actors.length),
    crit: hits ? crits / hits : 0,
    hits,
    powerful: kinds && kinds.powerful,
    rapid: kinds && kinds.rapid,
    double: kinds && kinds.double,
    maxHit,
    maxSkill,
    maxWho,
    best: b && {
      from: b.at * f.S,
      secs: spanSecs(f, [b.at, Math.min(span[1], b.at + k)]),
      dps: b.dmg / spanSecs(f, [b.at, Math.min(span[1], b.at + k)]),
    },
    gaps: g,
    gapSecs,
    gapShare: gapSecs / secs,
  }
}

export interface SkillRow {
  key: string
  name: string
  ids: number[]
  /** Whose skill: its color, and its name in our whole side's list. */
  color: string
  owner: string
  dmg: number
  /** Of the damage listed. */
  share: number
  hits: number
  crit: number
  avg: number
  /** Whole fight only. */
  max: number | null
  /** Times used in the span; null when uses are not known. */
  uses: number | null
}

/** Skills of `who` (or of everyone, each row one actor's skill) over `span`, biggest first; skills without damage there left out. */
export function skillRows(f: Fight, who: Who | null, span: Span, whole: boolean): SkillRow[] {
  const [a, z] = span
  const t0 = a * f.S,
    t1 = z * f.S
  const rows: SkillRow[] = []
  for (const w of who ? (who.parts ?? [who]) : f.actors) {
    const counts = new Map<string, number>()
    for (const u of w.uses) if (u.t >= t0 && u.t < t1) counts.set(u.name, (counts.get(u.name) ?? 0) + 1)
    for (const g of w.skills) {
      let dmg = 0,
        hits = 0,
        crits = 0
      for (const p of g.points) {
        if (p[0] < a || p[0] >= z) continue
        dmg += p[1]
        hits += p[2]
        crits += p[3]
      }
      if (!(dmg > 0)) continue
      rows.push({
        key: `${w.id}:${g.name}`,
        name: g.name,
        ids: g.ids,
        color: w.color,
        owner: w.name,
        dmg,
        share: 0,
        hits,
        crit: hits ? crits / hits : 0,
        avg: hits ? dmg / hits : 0,
        max: whole ? g.max : null,
        uses: w.uses.length ? (counts.get(g.name) ?? 0) : null,
      })
    }
  }
  const all = rows.reduce((s, r) => s + r.dmg, 0)
  for (const r of rows) r.share = all ? r.dmg / all : 0
  return rows.sort((x, y) => y.dmg - x.dmg)
}

export interface RotationLane {
  name: string
  ids: number[]
  times: number[]
}

/** One lane per skill `who` used: those that did damage in their order of damage, then the rest by name. */
export function rotation(who: Who): RotationLane[] {
  const byName = new Map<string, number[]>()
  for (const u of who.uses) {
    const l = byName.get(u.name)
    if (l) l.push(u.t)
    else byName.set(u.name, [u.t])
  }
  const order = new Map(who.skills.map((g, i) => [g.name, i]))
  const idsOf = new Map(who.skills.map((g) => [g.name, g.ids]))
  return [...byName]
    .sort(([x], [y]) => (order.get(x) ?? Infinity) - (order.get(y) ?? Infinity) || x.localeCompare(y))
    .map(([name, times]) => ({ name, ids: idsOf.get(name) ?? [], times }))
}

/** `x` averaged over the `k` points around each (half before, half after), as damage per second. */
export function perSecond(x: ArrayLike<number>, n: number, S: number, k: number): Float64Array {
  const out = new Float64Array(n)
  const h = Math.floor(k / 2)
  let sum = 0
  // Window [i - h, i + k - h).
  for (let i = 0; i < Math.min(n, k - h); i++) sum += x[i]!
  for (let i = 0; i < n; i++) {
    const lo = i - h,
      hi = i + k - h
    const from = Math.max(0, lo),
      to = Math.min(n, hi)
    out[i] = sum / ((to - from) * S)
    if (hi < n) sum += x[hi]!
    if (lo >= 0) sum -= x[lo]!
  }
  return out
}
