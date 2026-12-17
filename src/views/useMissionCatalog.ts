import { create } from '@bufbuild/protobuf'
import { ref, shallowRef, watch } from 'vue'
import { queryContent } from '../core/content'
import { ContentQuerySchema, ContentStatus, PageKind, type DailyMission } from '../proto/gen/mmk_pb'
import { useCoreStore } from '../stores/core'

export function useMissionCatalog() {
  const core = useCoreStore()
  const current = () => [core.combatFacts.processGeneration, core.combatFacts.sourceGeneration] as const
  const missions = shallowRef(new Map<string, DailyMission>())
  const retry = ref(0)
  const loading = ref(false)
  watch([() => current()[0], () => current()[1], () => core.character.region, retry],
    async ([, sourceGeneration, region], _, cleanup) => {
      let cancelled = false
      cleanup(() => { cancelled = true })
      missions.value = new Map()
      loading.value = false
      if (!region || !sourceGeneration) return
      loading.value = true
      try {
        const query = create(ContentQuerySchema, {
          region, sourceGeneration,
          body: { case: 'page', value: { kind: PageKind.DAILY_MISSION, limit: 2048 } },
        })
        for (let attempt = 0; attempt < 12 && !cancelled; attempt++) {
          const result = await queryContent(query, current)
          if (cancelled) return
          if (result.status === ContentStatus.NOT_READY || result.status === ContentStatus.BUSY) {
            await new Promise(resolve => setTimeout(resolve, 250))
            continue
          }
          if (result.status !== ContentStatus.OK || result.body.case !== 'page') return
          const table = new Map<string, DailyMission>()
          for (const { body } of result.body.value.items) {
            if (body.case !== 'dailyMission' || table.has(body.value.key)) return
            table.set(body.value.key, body.value)
          }
          missions.value = table
          return
        }
      } catch {
        // Leave snapshot counts and codes visible when the catalog is unavailable.
      } finally {
        if (!cancelled) loading.value = false
      }
    }, { immediate: true })

  function mission(key: bigint) {
    // Signed snapshot keys and unsigned catalog keys carry the same 32 bits.
    if (key < -2147483648n || key > 4294967295n) return undefined
    return missions.value.get(String(BigInt.asUintN(32, key)))
  }
  return { mission, loading, retry }
}
