// Values this device remembers between runs, in localStorage.
import { useStorage } from '@vueuse/core'
import type { Ref } from 'vue'

/** A stored string (JSON) as the type of `fallback`; `fallback` when it holds nothing usable. */
function parse<T>(raw: string | null, fallback: T): T {
  if (raw === null) return fallback
  let v: unknown
  try {
    v = JSON.parse(raw)
  } catch {
    return fallback
  }
  if (typeof fallback === 'boolean') return (typeof v === 'boolean' ? v : fallback) as T
  if (typeof fallback === 'number') {
    const n = Number(v)
    return (v !== null && v !== '' && Number.isFinite(n) ? n : fallback) as T
  }
  if (typeof fallback === 'string') return (typeof v === 'string' ? v : fallback) as T
  if (Array.isArray(fallback)) return (Array.isArray(v) ? v : fallback) as T
  return (v !== null && typeof v === 'object' ? v : fallback) as T
}

/** What `key` holds, as the type of `fallback`. */
export const readStored = <T>(key: string, fallback: T): T => parse(localStorage.getItem(key), fallback)

/** A ref kept in localStorage under `key`; `fallback` until something is stored. */
export function usePersisted<T>(key: string, fallback: T): Ref<T> {
  return useStorage<T>(key, fallback, localStorage, {
    serializer: { read: (raw) => parse(raw, fallback), write: (v) => JSON.stringify(v) },
    writeDefaults: false,
  }) as Ref<T>
}
