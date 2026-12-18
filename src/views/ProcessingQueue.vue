<script setup lang="ts">
import { computed, ref, shallowRef, watch } from 'vue'
import { ContentStatus, type PersonalProgress_Entry as Work } from '../proto/gen/mmk_pb'
import { validClock } from '../core/shop'
import { useCoreStore } from '../stores/core'
import { useSettingsStore } from '../stores/settings'
import PlayerSearch from './PlayerSearch.vue'
import { progressText } from './progressText'
import { lookupRecipes, recipeKey, type RecipeNames } from './recipeNames'
import { useProgressCatalog } from './useProgressCatalog'

const props = defineProps<{ work: Work[], sourceMs?: bigint, live: boolean }>()
const core = useCoreStore()
const settings = useSettingsStore()
const t = computed(() => progressText[settings.locale])
const filter = ref('')
const catalog = useProgressCatalog('processingRecipe', () => props.work.length > 0)
const names = shallowRef<RecipeNames>()
watch(catalog.entries, async (entries, _, cleanup) => {
  let cancelled = false
  cleanup(() => { cancelled = true })
  names.value = undefined
  const region = core.character.region
  const revision = catalog.revision.value
  if (!entries.length || !region || !revision) return
  const current = () => [core.combatFacts.processGeneration, core.combatFacts.sourceGeneration] as const
  const result = await lookupRecipes(entries, region, current()[1], revision, current, () => cancelled)
  if (!cancelled) names.value = result
})

function productName(key: bigint) {
  const product = catalog.lookup(key)?.product
  const result = product && names.value?.get(recipeKey(product))
  return result?.status === ContentStatus.OK ? result.text?.trim() : undefined
}

const groups = computed(() => {
  const search = filter.value.trim().toLocaleLowerCase()
  const result = new Map<bigint | undefined, { entry: Work, name?: string }[]>()
  for (const entry of props.work) {
    const name = productName(entry.key)
    if (!String(entry.key).includes(search) && !name?.toLocaleLowerCase().includes(search)) continue
    const rows = result.get(entry.count) ?? []
    rows.push({ entry, name })
    result.set(entry.count, rows)
  }
  return [...result].map(([facility, rows]) => ({ facility, rows }))
})
const count = computed(() => groups.value.reduce((sum, group) => sum + group.rows.length, 0))

function facilityName(code?: bigint) {
  const s = t.value
  // Only the six processing facilities have these meanings. Crafting starts at 6.
  const names = [s.smelting, s.wood, s.cloth, s.leather, s.herb, s.food]
  if (code === undefined) return s.facility + ' · ' + s.unknown
  return (names[Number(code)] ?? s.facility) + ' #' + code
}

// Wall time is local to this window. Replay and its shared copy stay on source time.
watch(() => props.live, (live, _, cleanup) => {
  if (!live) return
  function tick() {
    const now = Date.now()
    if (Number.isSafeInteger(now) && validClock(BigInt(now)) && BigInt(now) > core.workWallMs)
      core.workWallMs = BigInt(now)
  }
  tick()
  const timer = setInterval(tick, 1000)
  cleanup(() => clearInterval(timer))
}, { immediate: true })
const now = computed(() => {
  const source = props.sourceMs && validClock(props.sourceMs) ? props.sourceMs : 0n
  return props.live && core.workWallMs > source ? core.workWallMs : source
})
const date = computed(() => new Intl.DateTimeFormat(settings.locale, {
  year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false,
}))
function time(ms?: bigint) {
  return ms && validClock(ms) ? date.value.format(Number(ms)) : '—'
}
function remaining(ms: bigint) {
  const sec = Number((ms + 999n) / 1000n)
  const s = t.value
  return Math.floor(sec / 3600) + s.hours + ' ' + Math.floor(sec % 3600 / 60) + s.minutes + ' ' + sec % 60 + s.seconds
}

function estimate({ timeRaw: queue, other: ticks, finishMs: finish }: Work) {
  const s = t.value
  const unknown = { stage: s.unknown, start: undefined, left: '—', percent: undefined }
  if (!finish || !validClock(finish) || (queue && validClock(queue) && queue >= finish)) return unknown
  // Queue start includes hidden work. Only the individual duration can be subtracted.
  const duration = ticks && ticks > 0n && ticks % 10_000n === 0n ? ticks / 10_000n : undefined
  const start = duration && queue && validClock(queue) && finish - duration >= queue ? finish - duration : undefined
  const at = now.value
  if (!at) return { ...unknown, start }
  if (at >= finish) return { ...unknown, start, stage: s.awaiting }
  const left = remaining(finish - at)
  if (!start || !duration) return { ...unknown, left }
  if (at < start) return { ...unknown, start, left, stage: s.queued }
  const percent = Number((at - start) * 100n / duration)
  return { start, left, stage: s.inProgress, percent }
}

const facilities = computed(() => groups.value.map(({ facility, rows }) => ({
  facility, rows: rows.map(row => ({ ...row, ...estimate(row.entry) })),
})))
</script>

<template>
  <div class="work-filter">
    <PlayerSearch v-model="filter" :label="t.filter" />
    <span>{{ t.rows }} {{ count }}</span>
    <span>{{ t.workSearch }}</span>
  </div>
  <p>{{ t.estimate }} {{ live ? t.live : t.workClock }}</p>
  <p v-if="catalog.loading.value" role="status">{{ t.loadingRecipes }}</p>
  <p v-else-if="work.length && !catalog.revision.value">{{ t.workCodes }} <button @click="catalog.retry.value++">{{ t.retry }}</button></p>
  <div v-if="count" class="queues">
    <table v-for="{ facility, rows } in facilities" :key="String(facility)">
      <caption>{{ facilityName(facility) }} · {{ rows.length }}</caption>
      <tbody>
        <tr v-for="({ entry, name, stage, start, percent, left }, i) in rows" :key="i">
          <td>
            <div class="summary">
              <strong>{{ name }} #{{ entry.key }}</strong>
              <span>{{ stage }} <template v-if="percent !== undefined">{{ percent }}%</template></span>
              <span>{{ t.left }} {{ left }}</span>
            </div>
            <progress v-if="percent !== undefined" :aria-label="t.progress + ' · ' + (name ?? '') + ' #' + entry.key"
              :value="percent" max="100" />
            <div class="times">
              <span data-work-start>{{ t.workStart }} {{ time(start) }}</span>
              <span>{{ t.finish }} {{ time(entry.finishMs) }}</span>
            </div>
            <small>{{ t.start }} {{ time(entry.timeRaw) }} · {{ t.ticks }} {{ entry.other ?? '—' }}</small>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
  <p v-else>{{ t.empty }}</p>
</template>

<style scoped>
.work-filter, .summary, .times { display: flex; flex-wrap: wrap; gap: 4px 12px; align-items: center }
.work-filter { margin: 12px 0 }
button, input { max-width: 100%; padding: 5px 9px; border: 1px solid #665334; border-radius: 6px; color: #f5ead7; background: #211d18 }
button { cursor: pointer }
p, small, .work-filter { color: #ccbeaa }
p { margin: 8px 0 }
.queues { max-height: min(55vh, 34rem); overflow-y: auto; font-variant-numeric: tabular-nums }
table { table-layout: fixed; width: 100%; border-spacing: 0; overflow-wrap: anywhere }
caption { position: sticky; top: 0; padding: 6px 9px; background: #362c1f; color: #efca84; text-align: left; font-weight: 600 }
td { padding: 10px 9px; border-bottom: 1px solid #534433 }
.summary { color: #98e6cb }
strong { color: #f5ead7; margin-inline-end: auto }
progress { display: block; width: 100%; height: 8px; margin-top: 6px; accent-color: #98e6cb }
.times { margin-block: 5px; justify-content: space-between }
</style>
