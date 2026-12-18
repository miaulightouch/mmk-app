import { reactive, ref, shallowRef } from 'vue'
import type { Connection, EventMeta } from '../core/client'
import { invoke, remote } from '../remote'

interface Visit extends Connection {
  visit: string
  process: string
  source: string
}

interface RestockStatus {
  enabled: boolean
  policy: number
  until: number | null
}

// Keep this state outside CharacterOverview. The shared snapshot never
// carries the local page, the visit proof, the selection or the consent.
export function useRestockReminders() {
  const visit = shallowRef<Visit>()
  const enabled = ref(false)
  const pending = ref(false)
  const failed = ref(false)
  const uncertain = ref(false)
  const changed = ref(false)
  const sequence = ref(0)
  let selected: string[] = []
  let revision: bigint | undefined
  const policy = ref(0)
  let outstanding: string[][] = []

  function replace(keys: string[], version?: bigint) {
    const scope = visit.value
    if (remote || !scope || (keys.length && !version)) return
    if (enabled.value && version !== revision) keys = []
    if (!uncertain.value && keys.length === selected.length && keys.every((k, i) => k === selected[i])) return
    selected = keys
    revision = version
    enabled.value = !!keys.length
    failed.value = uncertain.value = false
    if (enabled.value) changed.value = false
    pending.value = true
    void send(scope, keys, String(version ?? 0n))
  }

  async function send(scope: Visit, products: string[], revision: string) {
    for (let attempt = 0; attempt < 2; attempt++) {
      const mine = ++sequence.value
      // Allow native code to verify the continuity of every intervening
      // selection even if the newest command arrives first.
      const intent = { ...scope, sequence: mine, products, revision,
        ...(policy.value && { policy: policy.value }), ...(outstanding.length && { preceding: outstanding }) }
      outstanding = [...outstanding, products].slice(-8)
      const ok = await invoke<boolean>('restock_apply', { intent }).catch(() => false)
      if (mine !== sequence.value) return
      if (ok) outstanding = []
      // Retry only a revoke, never an opt-in. A new user action supersedes
      // both the pending result and the right to retry.
      if (!ok && !products.length && !attempt) continue
      if (visit.value !== scope) return
      pending.value = false
      if (!ok) {
        if (products.length) replace([])
        else uncertain.value = true
        failed.value = true
      }
      return
    }
  }

  function reset() {
    replace([])
    visit.value = undefined
    outstanding = []
    failed.value = uncertain.value = pending.value = false
  }

  function witness(meta: EventMeta) {
    const stamp = meta.restock?.visit
    if (!meta.connection || !stamp || remote) return false
    const next = {
      ...meta.connection, process: String(meta.processGeneration),
      source: String(meta.sourceWatermark), visit: String(stamp),
    }
    const prior = visit.value
    if (prior && prior.visit === next.visit && prior.page === next.page &&
      prior.subscription === next.subscription && prior.source === next.source && prior.process === next.process) {
      return false
    }
    reset()
    visit.value = next
    return !!prior
  }

  async function check(mine: number): Promise<number | null> {
    const scope = visit.value
    if (!scope || mine !== sequence.value || pending.value || uncertain.value) return null
    const { page, subscription } = scope
    const status = await invoke<RestockStatus>('restock_check', { page, subscription, sequence: mine }).catch(() => null)
    if (mine !== sequence.value || scope !== visit.value) return null
    if (status && status.policy > policy.value) {
      policy.value = status.policy
      changed.value = true
      if (enabled.value) replace([])
      return null
    }
    if (!enabled.value) return null
    if (!status?.enabled || status.policy !== policy.value) {
      replace([])
      failed.value = true
      return null
    }
    return status.until
  }
  return reactive({ visit, policy, enabled, pending, failed, changed, uncertain, sequence, replace, reset, witness, check })
}
