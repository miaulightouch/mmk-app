// Gems and runes on the gear worn: what they give in all, and what swapping one for another would do to the damage
// of the hits we really dealt. The swap is worked out hit by hit from each hit's receipt (`HitView.calc`): the
// effects taken away and put in change the receipt's steps, and the hit's damage as it was dealt goes by the share
// that comes to. Only effects the core tells the kind of are counted (`GearEffect.kind`); the rest is shown as words.
import type { GearEffect, GearEffectKind, HitView, Gear, Socketable } from '@/types'

/** How far to trust a figure. `mid`: worked out from the receipts, with a rule not checked against the game; `low`: also a guess of how it stacks. */
export type Confidence = 'mid' | 'low'

/** Kinds that change a hit's damage in a way the receipt can follow. */
export const COUNTED: ReadonlySet<GearEffectKind> = new Set([
  'attack',
  'attackFlat',
  'damage',
  'final',
  'critRate',
  'critDamage',
  'powerfulDamage',
  'rapidDamage',
])

/** Kinds whose figure rests on a guess: how they stack, or whether the attack power we were told already holds them. */
const GUESSED: ReadonlySet<GearEffectKind> = new Set(['powerfulDamage', 'rapidDamage', 'attack', 'attackFlat'])

/** What effects add up to, by kind (what is not counted is left out). */
export type Sum = Partial<Record<GearEffectKind, number>>

export function sumEffects(effects: readonly GearEffect[]): Sum {
  const s: Sum = {}
  for (const e of effects) if (COUNTED.has(e.kind)) s[e.kind] = (s[e.kind] ?? 0) + e.value
  return s
}

/**
 * The effects to show for a gem or a rune in a socket or held: its own as the core tells them (a gem's rolls are in
 * them); where there are none, a rune's as the game's table has them. A gem with none shows none (not the table's,
 * which lack its rolls). INFERRED: that a rune carries no rolls of its own (no sample of one that does).
 */
export function shownEffects(
  own: readonly GearEffect[] | undefined,
  key: number,
  sockets: Record<number, Socketable | undefined>,
): readonly GearEffect[] {
  if (own?.length) return own
  const x = sockets[key]
  return x?.rune ? x.effects : []
}

/** Every effect a piece of gear gives through its sockets, its carved rune and its enchantment. */
export function gearEffects(g: Gear, sockets: Record<number, Socketable | undefined>): GearEffect[] {
  const out: GearEffect[] = []
  for (const k of g.socketKeys) if (k) out.push(...(sockets[k]?.effects ?? []))
  out.push(...g.runeEffects, ...g.enchantEffects)
  return out
}

/**
 * How the hits we dealt change when `remove` leaves and `add` comes in: the damage afterwards over the damage as dealt
 * (1: no change), over the hits that have a receipt. `gear` is all that the gear worn gives: a receipt's steps hold
 * only the effects put on us (the core's finding: a rune's or gem's own numbers make no effect on us), so what the
 * gear gives is taken as added to the steps' bonuses (an inference).
 */
export function swapRatio(
  hits: readonly HitView[],
  remove: Sum,
  add: Sum,
  gear: Sum = {},
  crit: number | null = null,
): { ratio: number; used: number } {
  const d = (k: GearEffectKind) => (add[k] ?? 0) - (remove[k] ?? 0)
  const eligible = hits.filter((h) => h.calc && h.amount > 0 && !h.tags.includes('dot'))
  if (!eligible.length) return { ratio: 1, used: 0 }
  // A critical hit's multiplier is the core's (`HitLog.crit`), the one the receipts were worked out with. Without it
  // what a change of crit rate or crit damage does cannot be worked out: no figure, rather than one from a guess.
  if (crit == null && (d('critRate') || d('critDamage'))) return { ratio: 1, used: 0 }
  const critFactor = crit ?? 1
  // Crit rate as seen in the hits (a swap changes the expected share, not the hits that were rolled).
  const crits = eligible.filter((h) => h.crit).length
  const rate = crits / eligible.length
  let before = 0
  let after = 0
  for (const h of eligible) {
    const c = h.calc!
    const sum = (kind: string) => c.steps.find((s) => s.kind === kind)?.factor ?? 1
    // `atk`, `dmg` and `other` steps are 1 + the sum of their sources; `final` multiplies.
    const atk = sum('atk') + (gear.attack ?? 0) + (gear.attackFlat ?? 0) / c.attack
    const dmg = sum('dmg') + (gear.damage ?? 0)
    let m = 1
    if (d('attack') || d('attackFlat')) m *= (atk + d('attack') + d('attackFlat') / c.attack) / atk
    if (d('damage')) m *= (dmg + d('damage')) / dmg
    if (d('final')) m *= (1 + (add.final ?? 0)) / (1 + (remove.final ?? 0))
    if (d('critDamage') && h.crit) m *= (critFactor + d('critDamage')) / critFactor
    if (d('powerfulDamage') && h.tags.includes('powerful')) m *= 1 + d('powerfulDamage')
    if (d('rapidDamage') && h.tags.includes('rapid')) m *= 1 + d('rapidDamage')
    before += h.amount
    after += h.amount * m
  }
  let ratio = after / before
  if (d('critRate')) {
    const r2 = Math.min(1, Math.max(0, rate + d('critRate')))
    ratio *= (1 + r2 * (critFactor - 1)) / (1 + rate * (critFactor - 1))
  }
  return { ratio, used: eligible.length }
}

export type Suggestion = {
  /** The item and the socket (counting from 0) it is about. */
  slot: Gear['slot']
  gearKey: number
  socket: number
  /** The socketable now there (0: none) and the one to put in. */
  from: number
  to: number
  /** Change in damage as a share (0.03: +3%). */
  change: number
  confidence: Confidence
}

/** Each socket of the gear worn with each gem or rune held that is not in it, best first; only those that change something counted. */
export function suggest(
  gear: readonly Gear[],
  sockets: Record<number, Socketable | undefined>,
  held: readonly { key: number; count: number }[],
  hits: readonly HitView[],
  crit: number | null,
): Suggestion[] {
  const out: Suggestion[] = []
  const free = new Map(held.map((h) => [h.key, h.count]))
  const all = sumEffects(gear.flatMap((g) => gearEffects(g, sockets)))
  for (const g of gear) {
    g.socketKeys.forEach((now, socket) => {
      const remove = sumEffects(sockets[now]?.effects ?? [])
      for (const [to, n] of free) {
        if (to === now || n <= 0) continue
        const add = sumEffects(sockets[to]?.effects ?? [])
        const kinds = new Set([...Object.keys(add), ...Object.keys(remove)]) as Set<GearEffectKind>
        if (!kinds.size) continue
        const { ratio, used } = swapRatio(hits, remove, add, all, crit)
        if (!used || Math.abs(ratio - 1) < 0.0005) continue
        out.push({
          slot: g.slot,
          gearKey: g.key,
          socket,
          from: now,
          to,
          change: ratio - 1,
          confidence: [...kinds].some((k) => GUESSED.has(k)) ? 'low' : 'mid',
        })
      }
    })
  }
  return out.sort((a, b) => b.change - a.change)
}

/** Effects in the words of the game that are not counted in a swap (shown, not ranked). */
export const uncounted = (effects: readonly GearEffect[]) => effects.filter((e) => !COUNTED.has(e.kind))
