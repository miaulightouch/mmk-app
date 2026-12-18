import { validClock, verifyShop } from '../core/shop'
import { itemKey } from './recipePlan'
import { Region, type PersonalProgress, type ShopProduct } from '../proto/gen/mmk_pb'

type Schedule = Pick<ShopProduct, 'restockCycle' | 'restockUtcOffsetMinutes'>

export { validClock }

const day = 86400000n
const periodMs = (cycle: string) => cycle === 'Weekly' ? 7n * day : day

export function restockRule(product: Schedule, region: Region) {
  const { restockCycle: cycle, restockUtcOffsetMinutes: minutes } = product
  if (region !== Region.TW && region !== Region.JP) return
  if (cycle === 'None' && minutes === 0) return null
  if (minutes !== (region === Region.TW ? 480 : 540)) return
  if (cycle === 'Weekly' || cycle === 'Daily') return { cycle, minutes }
}

// undefined is unverified or lacks a clock. Only null certifies no automatic cycle.
export function nextRestockMs(product: Schedule, region: Region, sourceMs: bigint): bigint | null | undefined {
  const rule = restockRule(product, region)
  if (!rule) return rule
  if (!validClock(sourceMs)) return
  // Anchor on Monday 1970-01-05 at 06:00 in the verified fixed offset.
  const anchor = 4n * day + BigInt(360 - rule.minutes) * 60000n
  const period = periodMs(rule.cycle)
  return sourceMs + period - (sourceMs - anchor) % period
}

export function limitKind(p?: ShopProduct) {
  if (!p) return 'unknown'
  if (p.limitScope === 'None' && p.purchaseLimit === 0) return 'unlimited'
  if (Number.isInteger(p.purchaseLimit) && p.purchaseLimit > 0 && p.purchaseLimit <= 0xffff_ffff) {
    if (p.limitScope === 'Account') return 'account'
    if (p.limitScope === 'Character') return 'character'
  }
  return 'unknown'
}

export function purchaseIndex(progress?: PersonalProgress) {
  const p = progress && verifyShop(progress, true)
  const rows = new Map(p?.shops.map(row => [String(Number(row.key) >>> 0), row]))
  return { rows, complete: p?.purchasesComplete, manual: p?.manualTabsComplete, tabs: new Set(p?.manualTabs) }
}

export function purchasesLeft(product: ShopProduct | undefined, index: ReturnType<typeof purchaseIndex>,
  region: Region, sourceMs: bigint) {
  if (!product || !itemKey(product.key) || !itemKey(product.tabKey)) return 'missingProduct'
  const kind = limitKind(product)
  if (kind === 'unknown') return 'unknownLimit'
  if (kind === 'unlimited') return 'unlimited'
  if (!index.complete) return 'incompletePurchases'
  const row = index.rows.get(product.key)
  if (!row) return 'noPurchase'
  const { count, timeRaw } = row
  if (!count || count > product.purchaseLimit || !timeRaw) return 'invalidPurchase'
  if (!validClock(sourceMs)) return 'noClock'
  if (timeRaw > sourceMs) return 'ahead'
  const next = nextRestockMs(product, region, sourceMs)
  if (next === undefined) return 'unknownRestock'
  if (next !== null) {
    if (!index.manual) return 'unknownManual'
    if (index.tabs.has(Number(product.tabKey))) return 'manualOverride'
    if (timeRaw < next - periodMs(product.restockCycle)) return product.purchaseLimit
  }
  return product.purchaseLimit - Number(count)
}
