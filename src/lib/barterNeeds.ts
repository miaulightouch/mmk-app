// The barter shops followed, as one character stands with them: each shop's stock, and the materials still to buy,
// short of what the character holds, in the player's own order. Shared by the shop stock page and the items page.
import { useIntervalFn } from '@vueuse/core'
import { storeToRefs } from 'pinia'
import { type Ref, computed, ref } from 'vue'
import { type ShopStock, needs, shopStock, sortShops } from '@/lib/barter'
import { useBarterStore } from '@/stores/barter'
import { useNamesStore } from '@/stores/names'
import type { CharacterProgress } from '@/types'

export function useBarterNeeds(char: Ref<CharacterProgress | undefined>, chars: Ref<CharacterProgress[]>) {
  const names = useNamesStore()
  const { tracked, order, needOrder } = storeToRefs(useBarterStore())
  const now = ref(Date.now() / 1000)
  useIntervalFn(() => (now.value = Date.now() / 1000), 30_000)

  const stocks = computed<ShopStock[]>(() => {
    const c = char.value
    if (!c) return []
    const only = new Set(tracked.value)
    const list = names.names.barterShops
      .map((s) => shopStock(c, s, now.value, only, chars.value))
      .filter((x) => x.rows.length)
      .map((x) => ({ ...x, key: x.shop.key }))
    return sortShops(list, order.value)
  })

  /** What the products still to buy cost, against what the character holds (bag and storages). */
  const inventory = computed(() => char.value?.records?.inventory ?? null)
  const wanted = computed(() => needs(stocks.value, inventory.value))
  /** The lacking ones in the player's own order (what is not in it yet goes last, in the default order). */
  const lacking = computed(() => {
    const at = (id: string) => {
      const i = needOrder.value.indexOf(id)
      return i < 0 ? Infinity : i
    }
    return wanted.value
      .filter((n) => n.missing !== null && n.missing > 0)
      .map((n, i) => ({ n, i }))
      .sort((a, b) => at(a.n.id) - at(b.n.id) || a.i - b.i)
      .map((x) => x.n)
  })
  /** Ones whose held amount is not known. */
  const unknown = computed(() => wanted.value.filter((n) => n.missing === null))
  /** The order the player gave the lacking ones (ids): kept first, then what was in the order before. */
  function reorder(ids: string[]) {
    needOrder.value = ids.concat(needOrder.value.filter((k) => !ids.includes(k)))
  }
  return { stocks, inventory, lacking, unknown, reorder }
}
