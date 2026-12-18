import { invoke as native } from '@tauri-apps/api/core'
import { ref } from 'vue'

const token = new URLSearchParams(globalThis.location?.search).get('token') || ''
export const remote = !!token && !('__TAURI_INTERNALS__' in window)
export const admin = ref(false)
export const connected = ref(false)
// Each new share has a new key. Once rejected, no response from this page
// (including a poll already in flight) can restore the previous share.
let revoked = false
if (remote) history.replaceState(null, '', '/')

export async function invoke<T>(cmd:string,args?:Record<string,unknown>):Promise<T>{
  if (!remote) return args?native<T>(cmd,args):native<T>(cmd)
  if (revoked) throw 'unavailable'
  const response=await fetch('/api',{method:'POST',headers:{Authorization:'Bearer '+token,'Content-Type':'application/json'},body:JSON.stringify({...args,cmd}),referrerPolicy:'no-referrer',cache:'no-store',signal:AbortSignal.timeout(8000)})
  if (response.status === 401) {
    revoked = true
    connected.value = false
    admin.value = false
  }
  if (!response.ok) throw response.status === 409 ? 'stale' : 'unavailable'
  const result = await response.json()
  if (revoked) throw 'unavailable'
  return result
}

// The receiving CharacterOverview owns these indexes and clears them on every refresh.
const localOnly = new Set([
  'account', 'roster', 'zones', 'players', 'seen', 'places', 'pendingMissions', 'jobResetNs', 'inventoryNs',
  'workUpdateMs', 'workFullNs', 'shopNs', 'shopIdentityZone', 'shopScopeRequired', 'shopBeforeZoneNs',
  'personalVisit', 'inferredVisit', 'stampedPlayer', 'ownerVisit',
])
const updateMarkers = new Set(['updatedItems', 'updatedMissions'])

export function serialize(data: unknown) {
  return JSON.stringify(data, (key, value) => {
    if (localOnly.has(key)) return undefined
    if (updateMarkers.has(key) && value instanceof Set) return [...value]
    return typeof value === 'bigint' ? { $big: String(value) } : value
  })
}
export function deserialize(data: string) {
  return JSON.parse(data, (key, value) => {
    if (localOnly.has(key)) return undefined
    if (updateMarkers.has(key)) return new Set(Array.isArray(value) ? value : [])
    return value && typeof value === 'object' && typeof value.$big === 'string' ? BigInt(value.$big) : value
  })
}
