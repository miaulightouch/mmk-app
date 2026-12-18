import { create } from '@bufbuild/protobuf'
import { ref, shallowRef, watch } from 'vue'
import { queryContent } from '../core/content'
import { ContentQuerySchema, ContentStatus, PageKind, type DailyMission, type PartTimeJob, type Region, type ShopProduct } from '../proto/gen/mmk_pb'
import { useCoreStore } from '../stores/core'

type Definition = { dailyMission: DailyMission, partTimeJob: PartTimeJob, shopProduct: ShopProduct }

export function useProgressCatalog<K extends keyof Definition>(
  type: K, enabled: () => boolean, getRegion?: () => Region | undefined, getSource?: () => bigint,
) {
  const kind = {
    dailyMission: PageKind.DAILY_MISSION,
    partTimeJob: PageKind.PART_TIME_JOB,
    shopProduct: PageKind.SHOP_PRODUCT,
  }[type]
  const core = useCoreStore()
  const current = () => [core.combatFacts.processGeneration, getSource?.() ?? core.combatFacts.sourceGeneration] as const
  const definitions = shallowRef(new Map<string, Definition[K]>())
  const retry = ref(0)
  const loading = ref(false)
  watch([() => current()[0], () => current()[1], getRegion ?? (() => core.character.region), enabled, retry],
    async ([, sourceGeneration, region, active], _, cleanup) => {
      let cancelled = false
      cleanup(() => { cancelled = true })
      definitions.value = new Map()
      loading.value = false
      if (!active || !region || !sourceGeneration) return
      loading.value = true
      try {
        const query = create(ContentQuerySchema, {
          region, sourceGeneration,
          body: { case: 'page', value: { kind, limit: 2048 } },
        })
        for (let attempt = 0; attempt < 12 && !cancelled; attempt++) {
          const result = await queryContent(query, current)
          if (cancelled) return
          if (result.status === ContentStatus.NOT_READY || result.status === ContentStatus.BUSY) {
            await new Promise(resolve => setTimeout(resolve, 250))
            continue
          }
          if (result.status !== ContentStatus.OK || result.body.case !== 'page') return
          if (result.body.value.nextCursor) return
          const table = new Map<string, Definition[K]>()
          for (const { body } of result.body.value.items) {
            if (body.case !== type || table.has(body.value.key)) return
            table.set(body.value.key, body.value as Definition[K])
          }
          definitions.value = table
          return
        }
      } catch {
        // Leave snapshot counts and codes visible when the catalog is unavailable.
      } finally {
        if (!cancelled) loading.value = false
      }
    }, { immediate: true })

  function lookup(key: bigint) {
    // Signed snapshot keys and unsigned catalog keys carry the same 32 bits.
    if (key < -2147483648n || key > 4294967295n) return undefined
    return definitions.value.get(String(BigInt.asUintN(32, key)))
  }
  return { lookup, definitions, loading, retry }
}
