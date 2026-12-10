// What the barter shop stock page follows. The app keeps it (in its config), so every device shows the same and any
// viewer may change it; each device also remembers it, to start with it before the app answers.
import { defineStore } from 'pinia'
import { ref, watch } from 'vue'
import { api } from '@/lib/backend'
import { usePersisted } from '@/lib/persisted'
import { DEFAULT_BARTER, type BarterTrack } from '@/types'
import { report } from '@/lib/report'

export const useBarterStore = defineStore('barter', () => {
  /** Product keys followed, the shops' order (keys), how they are laid out, and the materials' order (ids). */
  const tracked = usePersisted<number[]>('barter.tracked', [...DEFAULT_BARTER.tracked])
  const order = usePersisted<number[]>('barter.order', [...DEFAULT_BARTER.order])
  const byArea = usePersisted<boolean>('barter.byArea', DEFAULT_BARTER.byArea)
  const needOrder = usePersisted<string[]>('barter.needOrder', [...DEFAULT_BARTER.needOrder])
  /** The materials are taken apart into base ones (kept on this device only). */
  const expand = usePersisted<boolean>('barter.expand', false)
  /**
   * For an item made more than one way: the recipe the player picked, as its `recipeId` (what it takes and where it is
   * made, not its place in the list), by item key (this device only). One that no longer matches is dropped.
   */
  const recipePick = usePersisted<Record<number, string>>('barter.recipeChoice', {})

  const track = (): BarterTrack => ({
    tracked: tracked.value,
    order: order.value,
    byArea: byArea.value,
    needOrder: needOrder.value,
  })
  /** What the app last had (told, or sent): a change equal to it is not sent again. */
  const known = ref('')

  /** Take what the app holds. */
  function apply(b: BarterTrack) {
    known.value = JSON.stringify(b)
    tracked.value = b.tracked
    order.value = b.order
    byArea.value = b.byArea
    needOrder.value = b.needOrder
  }
  /** At start: the app's list, or (it has none yet) what this device remembered goes up to it. */
  function start(b: BarterTrack | null) {
    if (b) apply(b)
    else if (tracked.value.length || order.value.length || needOrder.value.length || !byArea.value) void send()
  }
  async function send() {
    const b = track()
    const json = JSON.stringify(b)
    if (json === known.value) return
    known.value = json
    try {
      await api.setBarter(b)
    } catch (e) {
      // Kept on this device; sent with the next change.
      report('setBarter')(e)
      known.value = ''
    }
  }
  watch([tracked, order, byArea, needOrder], () => void send(), { deep: true })

  return { tracked, order, byArea, needOrder, expand, recipePick, apply, start }
})
