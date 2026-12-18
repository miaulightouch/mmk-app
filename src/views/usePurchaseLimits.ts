import { computed } from 'vue'
import type { ShopProduct } from '../proto/gen/mmk_pb'
import { useCoreStore } from '../stores/core'
import { useSettingsStore } from '../stores/settings'
import { progressText } from './progressText'
import { limitKind, purchaseIndex, purchasesLeft } from './restock'
import { useRestock } from './useRestock'

export function usePurchaseLimits(enabled: () => boolean) {
  const clock = useRestock(enabled)
  const core = useCoreStore()
  const settings = useSettingsStore()
  const text = computed(() => progressText[settings.locale])
  const index = computed(() => {
    const actor = core.character
    const inv = actor.inventory
    const bound = enabled() && actor.confirmed && inv?.details && actor.region === clock.region.value &&
      (actor.sourceLive === undefined || actor.sourceLive === inv.liveCapture)
    return purchaseIndex(bound ? inv.progress : undefined)
  })

  function history(product: ShopProduct) {
    const count = index.value.rows.get(product.key)?.count
    return text.value.purchaseHistory + ' ' + (count ?? '—')
  }

  function limit(product?: ShopProduct) {
    const kind = limitKind(product)
    if (kind === 'unknown') return text.value.unknownLimit
    if (kind === 'unlimited') return text.value.unlimited
    return text.value[kind] + ' ' + product?.purchaseLimit
  }

  function remainingPurchases(product?: ShopProduct) {
    const left = purchasesLeft(product, index.value, clock.region.value, clock.source.value)
    return typeof left === 'number' ? text.value.purchaseEstimate + ' ' + left : text.value[left]
  }

  return { ...clock, history, limit, remainingPurchases }
}
