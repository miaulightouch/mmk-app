<script setup lang="ts">
import { computed } from 'vue'
import { useCombatStore } from '../stores/combat'
import { formatSummary, strings } from './i18n'
import { percent } from './trends'
import type { Stats } from './client'

const props = defineProps<{ stats: Stats }>()
const pair = defineModel<[string, string]>({ required: true })
defineEmits<{ close: [] }>()
const store = useCombatStore()
const t = computed(() => strings[store.locale])
const players = computed(() => new Map(props.stats.players.map(p => [p.instanceId, p])))
const ids = computed(() => [...new Set([...players.value.keys(), ...pair.value])])
function name(id: string) {
  return [store.aliases(id).name, players.value.get(id)?.playerName].filter(Boolean).join(' ')
}
function choose(side: number, event: Event) {
  const id = (event.target as HTMLSelectElement).value
  if (pair.value.includes(id) || !players.value.has(id)) return
  pair.value = side === 0 ? [id, pair.value[1]] : [pair.value[0], id]
}
function exact(amount?: string | null) {
  return amount == null ? '—' : BigInt(amount).toLocaleString(store.locale)
}
const metrics = computed(() => {
  const rows = pair.value.map(id => players.value.get(id))
  const labels = t.value
  const rates = rows.some(p => p?.rapid != null)
    ? ['critical', 'strong', 'rapid'] as const
    : ['critical', 'strong', 'combo', 'followUp'] as const
  return [
    { key: 'dps', label: 'DPS', values: rows.map(p => formatSummary(p?.dps ?? null, false, store.locale)) },
    { key: 'damage', label: labels.damage, values: rows.map(p => exact(p?.damage)) },
    { key: 'hits', label: labels.hit, values: rows.map(p => p?.hits ?? '—') },
    { key: 'shield', label: labels.shield, values: rows.map(p => exact(p?.shieldAbsorbed)) },
    ...rates.map(key => ({
      key, label: key === 'followUp' ? labels.pursuit : labels[key],
      values: rows.map(p => percent(p?.[key] ?? null)),
    })),
  ]
})
const skills = computed(() => {
  // Equal display names can describe unrelated skills. Match only observed ids.
  const rows = new Map<string, { label: string; values: string[] }>()
  for (const skill of props.stats.skills) {
    const side = pair.value.indexOf(skill.instanceId)
    if (side === -1) continue
    const label = (skill.skillName ?? '') + ' #' + skill.skillId
    const row = rows.get(skill.skillId) ?? { label, values: ['—', '—'] }
    row.values[side] = exact(skill.damage)
    rows.set(skill.skillId, row)
  }
  return Array.from(rows, ([id, row]) => ({ key: 'skill-' + id, ...row }))
})
const panels = computed(() => [
  { key: 'comparison', title: t.value.compare, rows: metrics.value },
  { key: 'comparison-skills', title: t.value.candidate + ' · ' + t.value.amount, rows: skills.value },
])
</script>

<template>
  <section v-for="(panel, index) in panels" :key="panel.key" class="card compare-table"
           :class="[panel.key, index ? 'casting' : 'ranking']">
    <div class="heading">
      <h2>{{ panel.title }}</h2>
      <button v-if="!index" class="ml-auto" data-testid="end-compare" @click="$emit('close')">{{ t.endCompare }}</button>
    </div>
    <div class="list" tabindex="0" :aria-label="panel.title">
      <table :aria-label="panel.title">
        <thead>
          <tr>
            <th scope="col">{{ index ? t.skill : t.actor }}</th>
            <th v-for="(id, side) in pair" :key="side" scope="col" :style="{ color: store.aliases(id).color }">
              <select v-if="!index" :aria-label="t.compare + ' ' + (side + 1)" :value="id" :title="name(id)"
                      @change="choose(side, $event)">
                <option v-for="actor in ids" :key="actor" :value="actor" :disabled="actor === pair[1 - side]">
                  {{ name(actor) }}
                </option>
              </select>
              <span v-else :title="name(id)">{{ name(id) }}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in panel.rows" :key="row.key" :data-compare-row="row.key">
            <th scope="row">{{ row.label }}</th>
            <td v-for="(value, side) in row.values" :key="side">{{ value }}</td>
          </tr>
        </tbody>
      </table>
      <div v-if="!panel.rows.length" class="empty">{{ t.noSkills }}</div>
    </div>
  </section>
</template>

<style scoped>
table { width:100%; table-layout:fixed; text-align:right; font-variant-numeric:tabular-nums }
th, td { padding:2px var(--gap); overflow-wrap:anywhere; border-bottom:1px solid var(--colors-stone-700) }
th:first-child { text-align:left; width:32% }
tbody th { font-weight:400; color:var(--colors-stone-300) }
tbody tr { height:calc(var(--row) * .75) }
tbody tr:first-child { font-weight:600; color:var(--colors-yellow-300) }
thead { position:sticky; top:0; background:var(--colors-stone-800) }
thead th { height:var(--th) }
thead span { display:block; overflow:hidden; text-overflow:ellipsis; white-space:nowrap }
.compare-table .list select { width:100%; color:inherit; background:var(--colors-stone-950) }
</style>
