// The barter shops followed, as one character stands with them: each shop's stock, and the materials still to buy,
// short of what the character holds, in the player's own order. Shared by the shop stock page and the items page.
import { useIntervalFn } from '@vueuse/core'
import { storeToRefs } from 'pinia'
import { type Ref, computed, ref, watch } from 'vue'
import { type Need, type ShopStock, heldIn, itemIndex, needs, shopView, sortShops } from '@/lib/barter'
import { defaultPicks, expand, keptPicks, recipeId, recipeIndex } from '@/lib/recipes'
import { useBarterStore } from '@/stores/barter'
import { t } from '@/lib/i18n'
import { useNamesStore } from '@/stores/names'
import { useProgressNow } from '@/stores/progressNow'
import type { CharacterProgress } from '@/types'

export function useBarterNeeds(char: Ref<CharacterProgress | undefined>) {
  const names = useNamesStore()
  const { tracked, order, needOrder, expand: expanding, recipePick } = storeToRefs(useBarterStore())
  /** What is left in the shops for the character, as it stands now by the game's rules (worked out by the app). */
  const standing = useProgressNow()
  /** Now, for the recipes open (asked again every half minute). */
  const now = ref(Date.now() / 1000)
  useIntervalFn(() => (now.value = Date.now() / 1000), 30_000)

  const stocks = computed<ShopStock[]>(() => {
    const c = standing.of(char.value?.id)
    if (!c) return []
    const only = new Set(tracked.value)
    const shops = new Map(names.names.barterShops.map((s) => [s.key, s]))
    const list = c.shops
      .flatMap((x) => {
        const shop = shops.get(x.shop)
        return shop ? [shopView(x, shop, only)] : []
      })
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
  const starts = computed(() => defaultPicks(recipes.value))
  /** The recipe picked for `key` (an index), when it is still in the list; -1: none picked, or it is gone. */
  const pickedAt = (key: number) => {
    const id = recipePick.value[key]
    return id === undefined ? -1 : recipeIndex(recipes.value, key, id)
  }
  const pickOf = (key: number) => {
    const at = pickedAt(key)
    return at >= 0 ? at : (starts.value.get(key) ?? 0)
  }
  // A pick the game data no longer has (changed or gone) is dropped: the item goes back to its default.
  watch(
    recipes,
    (list) => {
      if (!Object.keys(list).length) return // not loaded yet: nothing to check against
      const kept = keptPicks(list, recipePick.value)
      if (kept === recipePick.value) return
      const gone = Object.keys(recipePick.value).filter((k) => !(k in kept))
      console.warn('recipe picks the game data no longer has, back to the default:', gone)
      recipePick.value = kept
    },
    { immediate: true },
  )
  const itemNeed = (key: number, need: number, held: { bag: number; storage: number }): Need => {
    const info = names.names.items[key]
    return {
      id: `item:${key}`,
      kind: 'item',
      key,
      name: info?.name || t('items.itemLabel', { key }),
      icon: info?.icon ?? '',
      need,
      bag: held.bag,
      storage: held.storage,
      missing: null,
    }
  }
  /** The inventory by item key, built once for each inventory. */
  const byKey = computed(() => itemIndex(inventory.value))
  /** The materials taken apart (when the switch is on and the inventory is known): the base ones, and what is made. */
  const taken = computed(() => {
    if (!expanding.value || !inventory.value) return null
    const want = new Map<number, number>()
    for (const n of direct.value) if (n.kind === 'item') want.set(n.key, n.need)
    const nowSec = now.value
    const out = expand(
      want,
      (k) => {
        const h = heldIn(byKey.value, k)
        return h.bag + h.storage
      },
      recipes.value,
      pickOf,
      (r) => r.start <= nowSec,
    )
    // One flat list, like the materials as they are: each item to make (short by what of it is not held) and each
    // base material, in the order the products ask for them, then the ones met on the way down.
    // An item both made and taken as it is (a loop leads back to it) counts both.
    const row = (k: number): Need | undefined => {
      const m = out.made.get(k)
      const total = out.total.get(k)
      if (!m && total === undefined) return undefined
      const n = itemNeed(k, (m?.need ?? 0) + (total ?? 0), heldIn(byKey.value, k))
      n.missing = (m?.short ?? 0) + (out.base.get(k) ?? 0)
      return n
    }
    const keys = [...new Set([...want.keys(), ...out.made.keys(), ...out.total.keys()])]
    const rows = keys.flatMap((k) => row(k) ?? [])
    return { out, rows }
  })
  const wanted = computed<Need[]>(() => {
    const t = taken.value
    if (!t) return direct.value
    return [...direct.value.filter((n) => n.kind !== 'item'), ...t.rows]
  })
  /** The items to make (when taken apart), by key: how many ways there are and which is used. */
  const made = computed(
    () =>
      new Map(
        [...(taken.value?.out.made.keys() ?? [])].map((key) => {
          const ways = recipes.value[key]?.length ?? 1
          return [key, { ways, pick: Math.min(pickOf(key), ways - 1) }] as const
        }),
      ),
  )
  /** Take the next recipe of an item made in more than one way (kept by what it is, not by its place). */
  function nextRecipe(key: number) {
    const list = recipes.value[key]
    if (!list?.length) return
    const r = list[(pickOf(key) + 1) % list.length]
    if (!r) return
    recipePick.value = { ...recipePick.value, [key]: recipeId(r) }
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
