import { Region, type ShopProduct } from '../proto/gen/mmk_pb'

type Schedule = Pick<ShopProduct, 'restockCycle' | 'restockUtcOffsetMinutes'>

export function validClock(ms: bigint) {
  return ms >= 946684800000n && ms < 4102444800000n
}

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
  const day = 86400000n
  const anchor = 4n * day + BigInt(360 - rule.minutes) * 60000n
  const period = rule.cycle === 'Weekly' ? 7n * day : day
  return sourceMs + period - (sourceMs - anchor) % period
}
