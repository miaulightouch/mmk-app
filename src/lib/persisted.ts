// Values this device remembers between runs, in localStorage.
import { useStorage } from '@vueuse/core'
import type { Ref } from 'vue'

/** Something stored under `key` that cannot be read as the type of the fallback: said, never passed over quietly. */
function unusable(key: string, raw: string, why: unknown) {
  console.warn(`stored "${key}" is not usable, its default is used instead:`, raw, why)
}

/** A stored string (JSON) under `key` as the type of `fallback`; `fallback` when it holds nothing usable (logged). */
function parse<T>(key: string, raw: string | null, fallback: T): T {
  if (raw === null) return fallback
  let v: unknown
  try {
    v = JSON.parse(raw)
  } catch (e) {
    unusable(key, raw, e)
    return fallback
  }
  let ok: boolean
  if (typeof fallback === 'boolean') ok = typeof v === 'boolean'
  else if (typeof fallback === 'number') ok = v !== null && v !== '' && Number.isFinite(Number(v))
  else if (typeof fallback === 'string') ok = typeof v === 'string'
  else if (Array.isArray(fallback)) ok = Array.isArray(v)
  else ok = v !== null && typeof v === 'object' && !Array.isArray(v)
  if (!ok) {
    unusable(key, raw, `not a ${Array.isArray(fallback) ? 'list' : typeof fallback}`)
    return fallback
  }
  return (typeof fallback === 'number' ? Number(v) : v) as T
}

/** What `key` holds, as the type of `fallback`. */
export const readStored = <T>(key: string, fallback: T): T => parse(key, localStorage.getItem(key), fallback)

/** A ref kept in localStorage under `key`; `fallback` until something is stored. */
export function usePersisted<T>(key: string, fallback: T): Ref<T> {
  return useStorage<T>(key, fallback, localStorage, {
    serializer: { read: (raw) => parse(key, raw, fallback), write: (v) => JSON.stringify(v) },
    writeDefaults: false,
  }) as Ref<T>
}
