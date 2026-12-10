// What a settings form changed, to send only that (the app keeps the rest as it has it).

/** The fields of `next` whose value differs from `prev`'s (compared as JSON); all of them when there is no `prev`. */
export function changed<T extends object>(prev: T | null, next: T): Partial<T> {
  const out: Partial<T> = {}
  for (const k of Object.keys(next) as (keyof T)[]) {
    if (!prev || JSON.stringify(next[k]) !== JSON.stringify(prev[k])) out[k] = next[k]
  }
  return out
}
