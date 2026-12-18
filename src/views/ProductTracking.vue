<script setup lang="ts">
import { usePurchaseLimits } from './usePurchaseLimits'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { remote } from '../remote'
import { desktopText } from '../settings/desktop'
import { restockRule } from './restock'
import { InventoryDetails_Location as Location, NameKind, type ShopProduct } from '../proto/gen/mmk_pb'
import { useCoreStore } from '../stores/core'
import { useSettingsStore } from '../stores/settings'
import RecipeShortages from './RecipeShortages.vue'
import { itemKey } from './recipePlan'
import { progressText } from './progressText'
import { useProgressCatalog } from './useProgressCatalog'

const core = useCoreStore()
const session = core.trackingSession
let retired = false
onBeforeUnmount(() => { retired = true })
const current = () => !retired && session === core.trackingSession
const settings = useSettingsStore()
const t = computed(() => progressText[settings.locale])
const inventory = computed(() => core.character.inventory?.details)
const { restock, basis, history, limit, remainingPurchases } = usePurchaseLimits(() => !!inventory.value)
const { definitions, loading, retry, revision } = useProgressCatalog('shopProduct', () => !!inventory.value)
const products = computed(() => new Map([...definitions.value].filter(([key, p]) =>
  itemKey(key) && p.paymentItem > 0 && p.basePrice > 0)))

const filter = ref('')
const matches = computed(() => {
  const search = filter.value.trim().toLowerCase()
  return [...products.value.values()].filter(p =>
    [p.key, String(Number(p.key) | 0), p.rewardName, p.rewardParameter, p.paymentName, String(p.paymentItem)]
      .some(field => field.toLowerCase().includes(search)))
})

const tracked = computed(() => [...core.trackedProducts].flatMap(([key, count]) => {
  const product = products.value.get(key)
  return product ? [{ product, count }] : []
}))
const labels = computed(() => desktopText[settings.locale])
const scheduled = computed(() => tracked.value.flatMap(({ product }) =>
  core.character.region && restockRule(product, core.character.region) ? [product.key] : []))
const ready = computed(() => core.liveMode && core.restock.visit && revision.value && scheduled.value.length)
const status = computed(() => {
  const l = labels.value
  if (core.restock.pending) return l.restockPending
  if (core.restock.uncertain) return l.restockUncertain
  if (core.restock.changed) return l.restockChanged
  if (core.restock.failed) return l.restockFailed
  if (core.restock.enabled) return l.restockOn
  if (!scheduled.value.length) return l.restockNone
  return ready.value ? l.restockOff : l.restockWait
})
function toggle(event: Event) {
  if (!current() || remote) return
  const checked = (event.target as HTMLInputElement).checked
  if (!checked || ready.value) core.restock.replace(checked ? scheduled.value : [], revision.value)
}
function plan(product: ShopProduct, add: boolean) {
  if (!current() || products.value.get(product.key) !== product) return
  if (add) {
    if (!core.trackedProducts.has(product.key)) core.trackedProducts.set(product.key, 1n)
  } else {
    core.trackedProducts.delete(product.key)
    invalid.value = false
  }
  if (core.restock.enabled) core.restock.replace(scheduled.value, revision.value)
}
// Re-entering the route must not transfer consent to a newer catalog.
watch(loading, busy => {
  if (!busy && current() && core.restock.enabled) {
    core.restock.replace(revision.value ? scheduled.value : [], revision.value)
  }
})
// An inventory update may re-render the table in the middle of editing.
const draft = ref<{ key: string, text: string }>()
const invalid = ref(false)
function changeCount(event: Event, product: ShopProduct, previous: bigint) {
  // WebView can commit a focused input while removing the previous player's panel.
  if (!current() || !core.trackedProducts.has(product.key)) return
  draft.value = undefined
  const input = event.target as HTMLInputElement
  invalid.value = !/^[1-9]\d{0,19}$/.test(input.value)
  if (invalid.value) input.value = String(previous)
  else core.trackedProducts.set(product.key, BigInt(input.value))
}

const bag = computed(() => {
  const quantities = new Map<number, bigint>()
  for (const { kind, sheet, location, quantity } of inventory.value?.rows ?? []) {
    if (kind === NameKind.ITEM && location === Location.BAG && quantity > 0n) {
      quantities.set(sheet, (quantities.get(sheet) ?? 0n) + quantity)
    }
  }
  return quantities
})

const totals = computed(() => {
  const rows = inventory.value?.rows
  if (!rows) return []
  const items = new Map<number, { name: string, needed: bigint, bag: bigint, personal: bigint, shared: bigint }>()
  for (const { product, count } of tracked.value) {
    const { paymentItem, paymentName, basePrice } = product
    const item = items.get(paymentItem) ?? { name: paymentName, needed: 0n, bag: bag.value.get(paymentItem) ?? 0n, personal: 0n, shared: 0n }
    item.needed += BigInt(basePrice) * count
    items.set(paymentItem, item)
  }
  for (const { kind, sheet, location, quantity } of rows) {
    if (kind !== NameKind.ITEM || quantity <= 0n) continue
    const item = items.get(sheet)
    if (!item) continue
    if (location === Location.PERSONAL) item.personal += quantity
    if (location === Location.SHARED) item.shared += quantity
  }
  return [...items]
})
const paymentNames = computed(() => new Map(totals.value.map(([id, item]) => [id, item.name])))
const payments = computed(() => new Map(totals.value.map(([id, item]) => [id, item.needed])))
</script>

<template>
  <div class="tracking">
    <p>{{ t.trackingNote }}</p>
    <div v-if="!remote" class="consent">
      <label>
        <input type="checkbox" data-restock :checked="core.restock.enabled"
          :disabled="!core.restock.enabled && !ready" @change="toggle">
        {{ labels.restockTitle }} · <span role="status">{{ status }}</span>
      </label>
      <small>{{ labels.restockNote }}</small>
      <button v-if="core.restock.uncertain" @click="current() && core.restock.replace([])">{{ t.retry }}</button>
      <button v-else-if="core.restock.failed" @click="retry++">{{ t.retry }}</button>
    </div>
    <p v-if="!inventory" role="status">{{ t.noInventory }}</p>
    <p v-else-if="loading" role="status">{{ t.shopLoading }}</p>
    <p v-else-if="!products.size" role="status">
      {{ t.noPayments }} <button data-retry @click="retry++">{{ t.retry }}</button>
    </p>
    <template v-else>
      <p>{{ t.shopNote }} {{ t.restockNote }} {{ basis }}</p>
      <template v-if="tracked.length">
        <div class="scroll">
          <table data-totals>
            <thead><tr>
              <th>{{ t.payment }}</th><th>{{ t.needed }}</th><th>{{ t.bag }}</th>
              <th>{{ t.personalStorage }}</th><th>{{ t.sharedStorage }}</th><th>{{ t.shortage }}</th>
            </tr></thead>
            <tbody><tr v-for="[id, item] in totals" :key="id">
              <td>{{ item.name }} <small>#{{ id }}</small></td>
              <td>{{ item.needed }}</td><td>{{ item.bag }}</td>
              <td>{{ item.personal }}</td><td>{{ item.shared }}</td>
              <td :class="{ short: item.needed > item.bag }">{{ item.needed > item.bag ? item.needed - item.bag : 0 }}</td>
            </tr></tbody>
          </table>
        </div>
        <div class="scroll">
          <div class="plan" v-for="{ product: p, count } in tracked" :key="p.key">
            <span>
              {{ p.rewardName || p.rewardParameter }} <small>#{{ p.key }}</small>
              <small>{{ t.nextRestock }} · {{ restock(p) }}</small>
              <small>{{ history(p) }} · {{ t.limit }} {{ limit(p) }}</small>
              <strong data-purchase-limit>{{ remainingPurchases(p) }}</strong>
            </span>
            <span>{{ p.paymentName || '#' + p.paymentItem }} × {{ p.basePrice }}</span>
            <label>{{ t.planned }}
              <input data-count inputmode="numeric" :value="draft?.key === p.key ? draft.text : String(count)"
                @input="draft = { key: p.key, text: ($event.target as HTMLInputElement).value }"
                @change="changeCount($event, p, count)" @keydown.enter="($event.target as HTMLInputElement).blur()">
            </label>
            <button data-remove @click="plan(p, false)">{{ t.removeProduct }}</button>
          </div>
        </div>
        <p v-if="invalid" role="alert">{{ t.invalidCount }}</p>
      </template>
      <RecipeShortages :payments="payments" :payment-names="paymentNames" :stock="bag"
        :revision="revision" @refresh="retry++" />
      <label class="search">
        <input v-model="filter" type="search" :placeholder="t.shopFilter" :aria-label="t.shopFilter">
        {{ t.rows }} {{ matches.length }} / {{ products.size }}
      </label>
      <div v-if="matches.length" class="scroll catalog" :key="filter">
        <table data-products>
          <thead><tr><th>{{ t.product }}</th><th>{{ t.basePrice }}</th><th>{{ t.tracking }}</th></tr></thead>
          <tbody><tr v-for="p in matches" :key="p.key">
            <td>
              {{ p.rewardName || p.rewardParameter }} <small>#{{ p.key }}</small>
              <small>{{ t.nextRestock }} · {{ restock(p) }}</small>
              <small>{{ history(p) }} · {{ t.limit }} {{ limit(p) }}</small>
              <strong data-purchase-limit>{{ remainingPurchases(p) }}</strong>
            </td>
            <td>{{ p.paymentName || '#' + p.paymentItem }} × {{ p.basePrice }}</td>
            <td>
              <span v-if="core.trackedProducts.has(p.key)">{{ t.tracked }}</span>
              <button v-else data-track @click="plan(p, true)">{{ t.track }}</button>
            </td>
          </tr></tbody>
        </table>
      </div>
      <p v-else>{{ t.empty }}</p>
    </template>
  </div>
</template>

<style scoped>
.tracking { overflow-wrap: anywhere; font-variant-numeric: tabular-nums; color: #f5ead7 }
p, small { color: #ccbeaa }
small { display: block }
[data-purchase-limit] { color: #efca84 }
.short, [role=alert] { color: #ffa38b; font-weight: bold }
.scroll { max-height: 22vh; overflow: auto }
.catalog { max-height: 38vh }
table { width: 100%; text-align: left; border-spacing: 0 }
td, th { padding: 6px; border-bottom: 1px solid #423727 }
th { position: sticky; top: 0; background: #362c1f; color: #efca84 }
[data-totals] { min-width: 29rem }
[data-totals] td:not(:first-child) { white-space: nowrap }
.plan, .search { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 6px 0 }
.plan span { flex: 1 1 9rem }
.plan { border-bottom: 1px solid #534433 }
input, button { padding: 5px 9px; border: 1px solid #665334; border-radius: 6px; color: inherit; background: #211d18 }
button { cursor: pointer }
input { box-sizing: border-box; width: min(100%, 22rem) }
[data-count] { width: 7rem }
.consent { margin-block: .7rem }
.consent label { display: flex; gap: .4rem; align-items: center }
[data-restock] { width: 1rem; height: 1rem; flex: none; accent-color: #efca84 }
[data-products] { table-layout: fixed }
[data-products] th:last-child { width: 26% }
</style>
