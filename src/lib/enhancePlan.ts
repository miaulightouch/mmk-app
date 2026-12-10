// Equipment planning: what raising a carved rune one step takes, against what is held. The costs and chances are the
// game's tables'; what a failure does (the curses) is not known here, so only one try is counted.
import type { Gear, InventoryState, RuneEnhanceStep } from '@/types'

export type Need = { key: number; amount: number; held: number; lacking: number }
export type Plan = {
  gear: Gear
  step: RuneEnhanceStep
  /** How far the points are toward the step's points (0 to 1). */
  progress: number
  needs: Need[]
  /** The gold one try costs. */
  gold: number
}

/** The next step of each worn piece whose rune can be enhanced further, with what one try needs against what is held. */
export function plans(gear: readonly Gear[], inventory: InventoryState | null | undefined): Plan[] {
  const held = (key: number) => {
    const it = inventory?.items.find((x) => x.key === key)
    return it ? it.bag + it.accountStorage + it.characterStorage : 0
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
      needs: step.materials.map((m) => {
        const h = held(m.key)
        return { key: m.key, amount: m.amount, held: h, lacking: Math.max(0, m.amount - h) }
      }),
    })
  }
  return out
}
