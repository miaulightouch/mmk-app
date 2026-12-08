// The guild chat page's lines laid out: a divider at each day, and a line's sender named once for the lines they say in
// a row (a pause of `GAP_MS` or someone else's line starts the name again). Days are the device's own.
import type { ChatLine } from '@/types'

/** A pause this long names the sender again. */
export const GAP_MS = 5 * 60_000

export type ChatRow = { kind: 'day'; key: string; ms: number } | { kind: 'line'; line: ChatLine; head: boolean }

const pad = (n: number) => String(n).padStart(2, '0')

/** The day of `ms` as `YYYY-MM-DD` on this device. */
export function dayKey(ms: number): string {
  const d = new Date(ms)
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`
}

/** The span of a day given as `YYYY-MM-DD` (a date field's value) on this device: from its start until the next day's. */
export function dayRange(day: string): [number, number] | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day)
  if (!m) return null
  const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])]
  return [new Date(y, mo - 1, d).getTime(), new Date(y, mo - 1, d + 1).getTime()]
}

/** `lines` (oldest first) with the day dividers and which lines name their sender. */
export function rows(lines: readonly ChatLine[]): ChatRow[] {
  const out: ChatRow[] = []
  let day = ''
  let prev: ChatLine | null = null
  for (const line of lines) {
    const k = dayKey(line.timeMs)
    if (k !== day) {
      day = k
      prev = null
      out.push({ kind: 'day', key: k, ms: line.timeMs })
    }
    out.push({ kind: 'line', line, head: !prev || prev.sender !== line.sender || line.timeMs - prev.timeMs > GAP_MS })
    prev = line
  }
  return out
}

/** A colour for a sender's name, the same one every time. */
export function nameHue(name: string): number {
  let h = 0
  for (const c of name) h = (h * 31 + c.codePointAt(0)!) % 360
  return h
}

/** Lines heard live joined onto those shown: ones already shown (by number) are left out. */
export function join(shown: readonly ChatLine[], heard: readonly ChatLine[]): ChatLine[] {
  const have = new Set(shown.map((l) => l.id))
  const add = heard.filter((l) => !have.has(l.id))
  return add.length ? [...shown, ...add] : (shown as ChatLine[])
}
