// The barter shops' stock as it stands now. The game tells, for each product ever bought, how many times it was
// bought and when last; a purchase from before the cycle now running counts for nothing (the game does not
// zero them), so what is left is the limit less those of this cycle. The cycle's start is worked out from the
// character's reset time as the missions' (the shops' own is not known to be the same).
import type { BarterCycle, BarterProduct, BarterPurchaseState, BarterShop, CharacterProgress } from '@/types'

const DAY = 86400

export type BarterRow = {
  key: number
  /** What is got, with how many. */
  item: string
  amount: number
  price: number
  priceItem: string
  scope: BarterProduct['scope']
  conditional: boolean
  limit: number
  /** Times it can still be bought this cycle (`limit` if no limit is set: nothing to count). */
  left: number
}

export type BarterGroup = { npc: string; name: string; rows: BarterRow[] }

export type BarterBoard = {
  groups: BarterGroup[]
  /** Products with something left, of all. */
  open: number
  total: number
  /** When the cycle ends (Unix seconds; 0: not known). */
  reset: number
}

/** The reset after `now` that `told` (one of the character's, past or coming) leads to. */
export function nextReset(told: number, period: number, now: number): number {
  if (told <= 0) return 0
  return told > now ? told : told + Math.ceil((now - told + 1) / period) * period
}

export function barterBoard(
  c: Pick<CharacterProgress, 'dailyReset' | 'weeklyReset' | 'records'>,
  shops: BarterShop[],
  cycle: BarterCycle,
  now: number,
): BarterBoard {
  const period = cycle === 'daily' ? DAY : 7 * DAY
  const reset = nextReset(cycle === 'daily' ? c.dailyReset : c.weeklyReset, period, now)
  const from = reset > 0 ? reset - period : 0
  const bought = new Map<number, BarterPurchaseState>((c.records?.barter ?? []).map((p) => [p.product, p]))
  const groups = shops
    .filter((s) => s.cycle === cycle)
    .map((s) => ({
      npc: s.npc,
      name: s.name,
      rows: s.products
        .filter((p) => !(p.start > 0 && p.start > now) && !(p.end > 0 && p.end <= now))
        .map((p) => {
          const b = bought.get(p.key)
          const used = b && b.lastBuy >= from ? b.count : 0
          const left = p.limit > 0 ? Math.max(p.limit - used, 0) : 1
          return {
            key: p.key,
            item: p.item,
            amount: p.amount,
            price: p.price,
            priceItem: p.priceItem,
            scope: p.scope,
            conditional: p.conditional,
            limit: p.limit,
            left,
          }
        }),
    }))
    .filter((g) => g.rows.length)
  const rows = groups.flatMap((g) => g.rows)
  return { groups, open: rows.filter((r) => r.left > 0).length, total: rows.length, reset }
}
