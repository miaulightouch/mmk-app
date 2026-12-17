import type { EncounterPoint } from './client'

export type Strike = Extract<EncounterPoint, { kind: 'hit' }>
export type Curve = { id: string; color: string; points: ReturnType<typeof buckets> }
export const intervals = Array.from({ length: 30 }, (_, i) => i + 1)

export function createAliases() {
  const names = new Map<string, { name: string; color: string }>()
  return (id: string) => {
    const existing = names.get(id)
    if (existing) return existing
    const n = names.size
    const entry = { name: '#' + (n + 1), color: 'oklch(81% .145 ' + ((n * 137.508 + 90) % 360) + ')' }
    names.set(id, entry)
    return entry
  }
}

// Missing intervals are represented by their neighbors only. Storage is
// proportional to observed hits, even for a very long empty time span.
export function buckets(hits: Strike[], start: bigint, end: bigint, tenths: number) {
  if (end <= start || !hits.length) return []
  const interval = BigInt(tenths) * 100_000_000n
  const last = (end - start - 1n) / interval
  const sums = new Map<bigint, bigint>()
  for (const hit of hits) {
    const time = BigInt(hit.tsNs)
    if (time < start || time > end) continue
    // Only the full query can return a hit at the inclusive EOF.
    const bin = time === end ? last : (time - start) / interval
    sums.set(bin, (sums.get(bin) ?? 0n) + BigInt(hit.damage))
  }
  if (!sums.size) return []
  const indices = new Set([0n, last])
  for (const i of sums.keys()) {
    if (i > 0n) indices.add(i - 1n)
    indices.add(i)
    if (i < last) indices.add(i + 1n)
  }
  return Array.from(indices).sort((a,b) => Number(a-b)).map(i => {
    const time = start + interval * i
    const stop = i === last ? end : time + interval
    return { time, stop, value: Number(sums.get(i) ?? 0n) * 1e9 / Number(stop - time) }
  })
}

export function percent(value: number | null) {
  return value == null ? '—' : (100 * value).toFixed(1) + '%'
}

export function ratio(damage: string | null, total: string | null) {
  return damage == null || !Number(total) ? null : Number(damage) / Number(total)
}
