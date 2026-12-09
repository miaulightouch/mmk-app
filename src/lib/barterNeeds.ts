// The barter shops followed, as one character stands with them: each shop's stock, and the materials still to buy,
// short of what the character holds, in the player's own order. Shared by the shop stock page and the items page.
import { useIntervalFn } from '@vueuse/core'
import { storeToRefs } from 'pinia'
import { type Ref, computed, ref } from 'vue'
import { type Need, type ShopStock, needs, shopStock, sortShops } from '@/lib/barter'
import { defaultPicks, expand } from '@/lib/recipes'
import { useBarterStore } from '@/stores/barter'
import { useNamesStore } from '@/stores/names'
import type { CharacterProgress } from '@/types'

export function useBarterNeeds(char: Ref<CharacterProgress | undefined>, chars: Ref<CharacterProgress[]>) {
  const names = useNamesStore()
  const { tracked, order, needOrder, expand: expanding, recipePick } = storeToRefs(useBarterStore())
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
  const direct = computed(() => needs(stocks.value, inventory.value))

  const recipes = computed(() => names.names.recipes ?? {})
  const canExpand = computed(() => Object.keys(recipes.value).length > 0)
  /** What the items made in more than one way start with (the fewest base materials), and the player's picks over it. */
  const starts = computed(() => defaultPicks(recipes.value, (k) => !!names.names.items[k]?.name))
  const pickOf = (key: number) => recipePick.value[key] ?? starts.value.get(key) ?? 0
  const itemNeed = (key: number, need: number, held: { bag: number; storage: number }): Need => {
    const info = names.names.items[key]
    return {
      id: `item:${key}`,
      name: info?.name || `#${key}`,
      icon: info?.icon ?? '',
      need,
      bag: held.bag,
      storage: held.storage,
      missing: null,
    }
  }
  const heldOf = (key: number) => {
    const it = inventory.value?.items.find((x) => x.key === key)
    return { bag: it?.bag ?? 0, storage: (it?.accountStorage ?? 0) + (it?.characterStorage ?? 0) }
  }
  /** The materials taken apart (when the switch is on and the inventory is known): the base ones, and what is made. */
  const taken = computed(() => {
    if (!expanding.value || !inventory.value) return null
    const want = new Map<number, number>()
    for (const n of direct.value) if (n.id.startsWith('item:')) want.set(Number(n.id.slice(5)), n.need)
    const nowSec = now.value
    const out = expand(
      want,
      (k) => {
        const h = heldOf(k)
        return h.bag + h.storage
      },
      recipes.value,
      pickOf,
      (r) => r.start <= nowSec,
    )
    const baseNeeds = [...out.total].map(([k, total]) => {
      const n = itemNeed(k, total, heldOf(k))
      n.missing = out.base.get(k) ?? 0
      return n
    })
    return { out, baseNeeds }
  })
  const wanted = computed<Need[]>(() => {
    const t = taken.value
    if (!t) return direct.value
    return [...direct.value.filter((n) => !n.id.startsWith('item:')), ...t.baseNeeds]
  })
  /** The items made on the way (when taken apart): how many times, what it comes to, and how many ways there are. */
  const made = computed(() =>
    [...(taken.value?.out.made ?? [])].map(([key, m]) => {
      const info = names.names.items[key]
      const ways = recipes.value[key]?.length ?? 1
      return {
        key,
        name: info?.name || `#${key}`,
        icon: info?.icon ?? '',
        ...m,
        ways,
        pick: Math.min(pickOf(key), ways - 1),
      }
    }),
  )
  /** Take the next recipe of an item made in more than one way. */
  function nextRecipe(key: number) {
    const ways = recipes.value[key]?.length ?? 1
    recipePick.value = { ...recipePick.value, [key]: (pickOf(key) + 1) % ways }
  }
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
  return { stocks, inventory, lacking, unknown, reorder, expanding, made, nextRecipe, canExpand }
}
