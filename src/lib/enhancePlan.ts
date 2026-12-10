// Equipment planning: what raising a carved rune one step takes, against what is held. The costs and chances are the
// game's tables'; what a failure does (the curses) is not known here, so only one try is counted.
import { heldOf } from '@/lib/barter'
import type { Gear, InventoryState, RuneEnhanceStep } from '@/types'

export type Need = { key: number; amount: number; held: number; lacking: number }
export type Plan = {
  gear: Gear
  step: RuneEnhanceStep
  /**
   * How far the points are from the current step's start to the next step's (0 to 1). INFERRED: it matches one piece
   * (a weapon at +14, 40.9% on the game's screen, 40.95% here); how the screen rounds, and the other pieces, are not
   * checked, so the UI draws a bar and no number.
   */
  progress: number
  needs: Need[]
  /** What a try may also use (a choice, not a cost: never counted in what is lacking); null: this step cannot use one. */
  catalyst: Need | null
  /** The gold one try costs. */
  gold: number
}

/** The next step of each worn piece whose rune can be enhanced further, with what one try needs against what is held. */
export function plans(gear: readonly Gear[], inventory: InventoryState | null | undefined): Plan[] {
  // The storages count with the bag: INFERRED (see `heldOf`).
  const held = (key: number) => {
    const h = heldOf(inventory, key)
    return h.bag + h.storage
  }
  const need = (m: { key: number; amount: number }): Need => {
    const h = held(m.key)
    return { key: m.key, amount: m.amount, held: h, lacking: Math.max(0, m.amount - h) }
  }
  const out: Plan[] = []
  for (const g of gear) {
    const r = g.runeEnhance
    const step = r?.steps[0]
    if (!r || !step) continue
    out.push({
      gear: g,
      step,
      progress: step.points > r.base ? Math.min(1, Math.max(0, (r.points - r.base) / (step.points - r.base))) : 0,
      gold: step.gold,
      needs: step.materials.map(need),
      catalyst: step.catalyst ? need(step.catalyst) : null,
    })
  }
  return out
}
