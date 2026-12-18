<script setup lang="ts">
import { computed, shallowRef, watch } from 'vue'
import { ContentStatus, RecipeItemKind } from '../proto/gen/mmk_pb'
import { useCoreStore } from '../stores/core'
import { useSettingsStore } from '../stores/settings'
import { progressText } from './progressText'
import { lookupRecipes, type RecipeNames } from './recipeNames'
import { recipePlan } from './recipePlan'
import { useProgressCatalog } from './useProgressCatalog'

const props = defineProps<{
  payments: ReadonlyMap<number, bigint>
  paymentNames: ReadonlyMap<number, string>
  stock: ReadonlyMap<number, bigint>
  revision?: bigint
}>()
const emit = defineEmits<{ refresh: [] }>()
const settings = useSettingsStore()
const t = computed(() => progressText[settings.locale])
const core = useCoreStore()
const crafting = useProgressCatalog('craftingRecipe', () => true)
const processing = useProgressCatalog('processingRecipe', () => true)
const loading = computed(() => crafting.loading.value || processing.loading.value)
const calculate = computed(() => {
  if (loading.value || !props.revision || props.revision !== crafting.revision.value ||
    props.revision !== processing.revision.value) return
  return recipePlan(crafting.definitions.value.values(), processing.definitions.value.values())
})
const plan = computed(() => calculate.value?.(props.payments, props.stock))

function retry() {
  // A newer catalog requires a fresh shop projection as well.
  if ([crafting, processing].some(table => (table.revision.value ?? 0n) > (props.revision ?? 0n))) {
    emit('refresh')
  } else {
    crafting.retry.value++
    processing.retry.value++
  }
}

const names = shallowRef<RecipeNames>()
watch(calculate, async (ready, _, cleanup) => {
  let cancelled = false
  cleanup(() => { cancelled = true })
  names.value = undefined
  const region = core.character.region
  if (!ready || !region || !props.revision) return
  const current = () => [core.combatFacts.processGeneration, core.combatFacts.sourceGeneration] as const
  const result = await lookupRecipes([...crafting.entries.value, ...processing.entries.value],
    region, current()[1], props.revision, current, () => cancelled)
  if (!cancelled) names.value = result
}, { immediate: true })

function label(item: number) {
  const known = props.paymentNames.get(item)
  if (known) return known + ' #' + item
  const name = names.value?.get(RecipeItemKind.ITEM + '/' + item)
  return name?.status === ContentStatus.OK && name.text ? name.text + ' #' + item : '#' + item
}
</script>

<template>
  <div v-if="payments.size">
    <p v-if="loading" data-recipes-loading role="status">{{ t.loadingRecipes }}</p>
    <p v-else-if="!plan" role="status">
      {{ t.noRecipes }} <button data-retry-recipes @click="retry">{{ t.retry }}</button>
    </p>
    <div v-else data-recipes>
      <p>{{ t.recipeNote }}</p>
      <template v-if="plan.unresolved.length">
        <h4 class="partial">{{ t.unresolved }} ({{ plan.unresolved.length }})</h4>
        <div class="scroll">
          <table data-unresolved>
            <thead><tr><th>{{ t.recipeItem }}</th><th>{{ t.shortage }}</th><th>{{ t.reason }}</th></tr></thead>
            <tbody>
              <tr v-for="r in plan.unresolved" :key="r.item" :data-item="r.item" :data-reason="r.reason"
                :data-needed="r.needed" :data-bag="r.bag" :data-shortage="r.shortage">
                <td>{{ label(r.item) }}</td><td>{{ r.shortage }}</td>
                <td>{{ r.reason === 'cycle' ? t.recipeCycle : t[r.reason] }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
      <h4>{{ t.materials }} ({{ plan.materials.length }})</h4>
      <div v-if="plan.materials.length" class="scroll">
        <table data-materials>
          <thead><tr><th>{{ t.recipeItem }}</th><th>{{ t.needed }}</th><th>{{ t.bag }}</th><th>{{ t.shortage }}</th></tr></thead>
          <tbody>
            <tr v-for="r in plan.materials" :key="r.item" :data-item="r.item"
              :data-needed="r.needed" :data-bag="r.bag" :data-shortage="r.shortage">
              <td>{{ label(r.item) }}</td><td>{{ r.needed }}</td><td>{{ r.bag }}</td><td class="partial">{{ r.shortage }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-else-if="plan.steps.length">{{ t.noMaterials }}</p>
      <p v-else-if="!plan.unresolved.length">{{ t.enough }}</p>
      <template v-if="plan.steps.length">
        <h4>{{ t.recipeSteps }} ({{ plan.steps.length }})</h4>
        <div class="scroll">
          <table data-steps>
            <thead><tr>
              <th>{{ t.recipeItem }}</th><th>{{ t.shortage }}</th><th>{{ t.perBatch }}</th>
              <th>{{ t.batches }}</th><th>{{ t.inputs }}</th>
            </tr></thead>
            <tbody>
              <tr v-for="r in plan.steps" :key="r.item" :data-item="r.item" :data-recipe="r.key" :data-kind="r.kind"
                :data-needed="r.needed" :data-bag="r.bag" :data-shortage="r.shortage" :data-batches="r.batches" :data-yield="r.output">
                <td>{{ label(r.item) }}<small>{{ t[r.kind] }} #{{ r.key }}</small></td>
                <td>{{ r.shortage }}</td><td>{{ r.output }}</td><td>{{ r.batches }}</td>
                <td><div v-for="[id, amount] in r.inputs" :key="id">{{ label(id) }} × {{ amount * r.batches }}</div></td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
.scroll { max-height: 24vh; overflow: auto }
table { width: 100%; min-width: 24rem; text-align: left; border-spacing: 0 }
[data-steps] { min-width: 34rem }
td, th { padding: 6px; border-bottom: 1px solid #423727 }
td:not(:first-child, :last-child), [data-materials] td:last-child { white-space: nowrap }
th { position: sticky; top: 0; background: #362c1f; color: #efca84 }
h4 { margin: 10px 0 4px }
p, small { color: #ccbeaa }
small { display: block }
.partial { color: #ffa38b }
button { cursor: pointer; padding: 5px 9px; border: 1px solid #665334; border-radius: 6px; color: inherit; background: #211d18 }
</style>
