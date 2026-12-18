<script setup lang="ts">
import { computed, ref } from 'vue'
import { useSettingsStore } from '../stores/settings'
import type { Region } from '../proto/gen/mmk_pb'
import { progressText } from './progressText'
import { useProgressCatalog } from './useProgressCatalog'

const props = defineProps<{ region: Region | undefined, source: bigint }>()
const settings = useSettingsStore()
const t = computed(() => progressText[settings.locale])
const { definitions, loading, retry } = useProgressCatalog('partTimeJob', () => true,
  () => props.region, () => props.source)
const filter = ref('')
const jobs = computed(() => {
  const s = t.value
  const category: Record<string, string> = { Basic: s.basic, Special: s.special, DayOfWeek: s.weekday }
  const difficulty: Record<string, string> = { Easy: s.easy, Normal: s.normal, Hard: s.hard }
  const search = filter.value.trim().toLowerCase()
  return Array.from(definitions.value.values(), job => ({
    key: job.key,
    objective: job.objective,
    category: category[job.category] ?? '—',
    difficulty: difficulty[job.difficulty] ?? '—',
  })).filter(job => Object.values(job).some(field => field.toLowerCase().includes(search)))
})
</script>

<template>
  <div class="jobs">
    <p>{{ t.jobNote }}</p>
    <p v-if="loading" role="status">{{ t.loadingJobs }}</p>
    <p v-else-if="!definitions.size" role="status">
      {{ t.noJobs }} <button @click="retry++">{{ t.retry }}</button>
    </p>
    <template v-else>
      <label>
        <input v-model="filter" type="search" :aria-label="t.jobFilter" :placeholder="t.jobFilter">
        {{ t.rows }} {{ jobs.length }} / {{ definitions.size }}
      </label>
      <div v-if="jobs.length" class="scroll" :key="filter">
        <table>
          <thead><tr>
            <th>{{ t.objective }}</th><th>{{ t.category }}</th>
            <th>{{ t.difficulty }}</th><th>{{ t.code }}</th>
          </tr></thead>
          <tbody><tr v-for="job in jobs" :key="job.key">
            <td>{{ job.objective }}</td><td>{{ job.category }}</td>
            <td>{{ job.difficulty }}</td><td>{{ job.key }}</td>
          </tr></tbody>
        </table>
      </div>
      <p v-else>{{ t.empty }}</p>
    </template>
  </div>
</template>

<style scoped>
.jobs { font-size: 14px; color: #f5ead7 }
p { color: #ccbeaa; margin: 8px 0 }
label { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin-bottom: 8px }
input, button { border: 1px solid #665334; border-radius: 6px; padding: 5px 9px; background: #211d18; color: inherit }
input { width: min(100%, 22rem) }
button { cursor: pointer }
.scroll { max-height: 45vh; overflow: auto }
table { width: 100%; text-align: left; table-layout: fixed; border-spacing: 0; overflow-wrap: anywhere }
th, td { padding: 6px; border-bottom: 1px solid #423727 }
th { position: sticky; top: 0; background: #362c1f; color: #efca84 }
th:first-child { width: 28% }
th:last-child { width: 34% }
td:last-child { font-size: 12px; color: #ccbeaa }
</style>
