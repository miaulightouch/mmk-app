<script setup lang="ts">
import { computed, ref } from 'vue'
import type { PersonalProgress, PersonalProgress_Entry } from '../proto/gen/mmk_pb'
import { useSettingsStore } from '../stores/settings'
import { progressText, type jobLabels } from './progressText'

const props = defineProps<{
  progress: PersonalProgress
  jobFor: (entry: PersonalProgress_Entry) => ReturnType<typeof jobLabels> | undefined
  loading: boolean
  available: boolean
  time: (ms?: bigint) => string
  eta: (ms?: bigint) => string
  updated?: ReadonlySet<string> | undefined
}>()
defineEmits<{ retry: [] }>()
const settings = useSettingsStore()
const t = computed(() => progressText[settings.locale])
const filter = ref('')
const state = ref('all')
const records = computed(() => props.progress.quests.flatMap(row => {
  const job = props.jobFor(row)
  if (!job) return []
  const at = props.time(row.acceptedMs)
  const accepted = row.acceptedMs === 0n ? 'unrecorded' : at === '—' ? 'unknown' : 'recorded'
  return [{ row, job, at, accepted }]
}))
const incomplete = computed(() => props.progress.quests.some(row =>
  row.partTimeId !== 0 && !props.jobFor(row)))
const matches = computed(() => {
  const search = filter.value.trim().toLowerCase()
  return records.value.filter(({ row, job, accepted }) => {
    if (state.value === 'pending' && (accepted !== 'recorded' || row.claimed !== false)) return false
    if (state.value === 'rewarded' && row.claimed !== true) return false
    if (state.value === 'unrecorded' && accepted !== 'unrecorded') return false
    return Object.values(job).some(value => value.toLowerCase().includes(search))
  })
})
</script>

<template>
  <div class="my-jobs">
    <p>{{ t.myJobsNote }}</p>
    <p v-if="!progress.questsReady" role="status">{{ t.invalidQuests }}</p>
    <p v-else-if="loading" role="status">{{ t.loadingJobs }}</p>
    <p v-else-if="!available" role="status">
      {{ t.noJobs }} <button @click="$emit('retry')">{{ t.retry }}</button>
    </p>
    <template v-else>
      <p v-if="incomplete" data-missing-job role="status">{{ t.missingJob }}</p>
      <div v-if="records.length || !incomplete" class="controls">
        <input v-model="filter" type="search" :aria-label="t.jobFilter" :placeholder="t.jobFilter">
        <select v-model="state" :aria-label="t.jobState">
          <option value="all">{{ t.allJobs }}</option>
          <option value="pending">{{ t.pending }}</option>
          <option value="rewarded">{{ t.claimed }}</option>
          <option value="unrecorded">{{ t.unrecorded }}</option>
        </select>
        <span data-job-count>{{ t.rows }} {{ matches.length }} / {{ records.length }}</span>
      </div>
      <div v-if="matches.length" class="scroll">
        <table>
          <thead><tr><th>{{ t.jobs }}</th><th>{{ t.jobState }}</th><th>{{ t.progress }} · {{ t.expiry }}</th></tr></thead>
          <tbody>
            <tr v-for="{ row, job, at, accepted } in matches" :key="String(row.questInstance)">
              <td>
                <strong>{{ job.objective }}</strong>
                <div>{{ job.category }} · {{ job.difficulty }}</div>
                <small>{{ job.key }}</small>
              </td>
              <td>
                <div :data-accepted="accepted">{{ accepted === 'recorded' ? t.jobTime + ' ' + at
                  : accepted === 'unrecorded' ? t.unrecorded : t.jobTime + ' ' + t.unknown }}</div>
                <div :data-claimed="row.claimed == null ? 'unknown' : row.claimed ? 'yes' : 'no'">
                  {{ row.claimed == null ? t.reward + ' ' + t.unknown : row.claimed ? t.claimed : t.unclaimed }}
                </div>
              </td>
              <td>
                <span data-step>{{ t.step }} {{ row.count ?? '—' }}</span> ·
                <span data-stack>{{ t.stack }} {{ row.other ?? '—' }}</span>
                <div data-expiry :aria-label="t.expiry">{{ time(row.timeRaw) }}</div>
                <div v-if="time(row.timeRaw) !== '—'">{{ eta(row.timeRaw) }}</div>
                <small v-if="updated?.has('quests/' + row.questInstance)">{{ t.updated }}</small>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-else-if="records.length || !incomplete" data-empty-job>{{ records.length ? t.empty : t.noPersonalJobs }}</p>
    </template>
  </div>
</template>

<style scoped>
.my-jobs { color: #f5ead7; overflow-wrap: anywhere }
p, small { color: #ccbeaa }
.controls { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 8px }
input, select, button { border: 1px solid #665334; border-radius: 6px; padding: 5px 9px; background: #211d18; color: inherit; max-width: 100%; box-sizing: border-box }
input { width: 22rem }
button, select { cursor: pointer }
.scroll { max-height: 45vh; overflow: auto }
table { width: 100%; text-align: left; table-layout: fixed; border-spacing: 0 }
th, td { padding: 6px; border-bottom: 1px solid #423727 }
th { position: sticky; top: 0; background: #362c1f; color: #efca84 }
@media (max-width: 540px) {
  table, tbody, tr, td { display: block }
  thead { display: none }
  td { border: 0; padding: 3px 6px }
  tr { padding: 6px 0; border-bottom: 1px solid #665334 }
  [data-expiry]::before { content: attr(aria-label) " " }
}
</style>
