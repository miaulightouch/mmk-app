import { reactive, ref, shallowRef } from 'vue'
import type { Connection, EventMeta } from '../core/client'
import { invoke, remote } from '../remote'

interface Visit extends Connection {
  visit: string
  process: string
  source: string
}

// Keep this state outside CharacterOverview. The shared snapshot never
// carries the local page, the visit proof, the selection or the consent.
export function useRestockReminders() {
  const visit = shallowRef<Visit>()
  const enabled = ref(false)
  const pending = ref(false)
  const failed = ref(false)
  const sequence = ref(0)
  let selected: string[] = []
  let revision: bigint | undefined

  function replace(keys: string[], version?: bigint) {
    const scope = visit.value
    if (remote || !scope) return
    if (keys.length && !version) return
    if (enabled.value && version !== revision) keys = []
    if (keys.length === selected.length && keys.every((k, i) => k === selected[i])) return
    const mine = ++sequence.value
    selected = keys
    revision = version
    enabled.value = !!keys.length
    failed.value = false
    pending.value = true
    const intent = { ...scope, sequence: mine, products: keys, revision: String(version ?? 0n) }
    void invoke<boolean>('restock_apply', { intent }).catch(() => false).then(ok => {
      if (mine !== sequence.value || visit.value !== scope) return
      pending.value = false
      if (!ok) {
        if (keys.length) replace([])
        failed.value = true
      }
    })
  }

  function reset() {
    replace([])
    visit.value = undefined
    failed.value = pending.value = false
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

  async function check(mine: number) {
    const scope = visit.value
    if (!scope || !enabled.value || mine !== sequence.value || pending.value) return false
    const { page, subscription } = scope
    const ok = await invoke<boolean>('restock_check', { page, subscription, sequence: mine }).catch(() => false)
    if (mine !== sequence.value || scope !== visit.value) return false
    if (!ok) {
      replace([])
      failed.value = true
    }
    return ok
  }
  return reactive({ visit, enabled, pending, failed, sequence, replace, reset, witness, check })
}
