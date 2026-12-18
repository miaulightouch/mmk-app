import { create } from '@bufbuild/protobuf'
import { ref, shallowRef, watch } from 'vue'
import { queryContent } from '../core/content'
import {
  ContentQuerySchema, ContentStatus, PageKind, RecipeItemKind,
  type ContentEntry, type CraftingRecipe, type ProcessingRecipe, type DailyMission,
  type PartTimeJob, type Region, type ShopProduct,
} from '../proto/gen/mmk_pb'
import { itemKey } from './recipePlan'
import { useCoreStore } from '../stores/core'

type Definition = {
  craftingRecipe: CraftingRecipe
  processingRecipe: ProcessingRecipe
  dailyMission: DailyMission
  partTimeJob: PartTimeJob
  shopProduct: ShopProduct
}

// An unidentified output could hide a competing route. Keep known items
// with unusable quantities or inputs for the planner to flag individually.
function knownOutputs(body: ContentEntry['body']) {
  const outputs = body.case === 'craftingRecipe' ? body.value.products
    : body.case === 'processingRecipe' ? [body.value.product] : []
  return outputs.length > 0 && outputs.every(output => output && itemKey(output.key) &&
    output.kind !== RecipeItemKind.UNSPECIFIED && RecipeItemKind[output.kind] !== undefined)
}

export function useProgressCatalog<K extends keyof Definition>(
  type: K, enabled: () => boolean, getRegion?: () => Region | undefined, getSource?: () => bigint,
) {
  const kind = {
    dailyMission: PageKind.DAILY_MISSION,
    partTimeJob: PageKind.PART_TIME_JOB,
    shopProduct: PageKind.SHOP_PRODUCT,
    craftingRecipe: PageKind.CRAFTING_RECIPE,
    processingRecipe: PageKind.PROCESSING_RECIPE,
  }[type]
  const core = useCoreStore()
  const current = () => [core.combatFacts.processGeneration, getSource?.() ?? core.combatFacts.sourceGeneration] as const
  const definitions = shallowRef(new Map<string, Definition[K]>())
  const recipes = type === 'craftingRecipe' || type === 'processingRecipe'
  const entries = shallowRef<ContentEntry[]>([])
  const revision = ref<bigint>()
  const retry = ref(0)
  const loading = ref(false)
  watch([() => current()[0], () => current()[1], getRegion ?? (() => core.character.region), enabled, retry],
    async ([, sourceGeneration, region, active], _, cleanup) => {
      let cancelled = false
      cleanup(() => { cancelled = true })
      definitions.value = new Map()
      revision.value = undefined
      entries.value = []
      loading.value = false
      if (!active || !region || !sourceGeneration) return
      loading.value = true
      try {
        const table = new Map<string, Definition[K]>()
        const rows: ContentEntry[] = []
        const cursors = new Set<string>()
        let cursor = ''
        let version: bigint | undefined
        let busy = 0
        while (!cancelled) {
          const query = create(ContentQuerySchema, {
            region, sourceGeneration,
            body: { case: 'page', value: { kind, limit: 2048, cursor } },
          })
          const result = await queryContent(query, current)
          if (cancelled) return
          if (result.status === ContentStatus.NOT_READY || result.status === ContentStatus.BUSY) {
            if (++busy >= 12) return
            await new Promise(resolve => setTimeout(resolve, 250))
            continue
          }
          if (result.status !== ContentStatus.OK || result.body.case !== 'page') return
          const { items, nextCursor } = result.body.value
          if (recipes) {
            // The paired service bounds a complete catalog at 2048 rows.
            if (!items.length || table.size + items.length > 2048 || cursors.has(nextCursor)) return
            if (version !== undefined && version !== result.revision) return
            version = result.revision
          } else if (nextCursor) return
          for (const { body } of items) {
            if (body.case !== type || table.has(body.value.key)) return
            if (recipes && (!itemKey(body.value.key) || !knownOutputs(body))) return
            table.set(body.value.key, body.value as Definition[K])
          }
          if (recipes) rows.push(...items)
          if (nextCursor) {
            cursors.add(nextCursor)
            cursor = nextCursor
            continue
          }
          revision.value = result.revision
          entries.value = rows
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
  return { lookup, definitions, loading, retry, revision, entries }
}
