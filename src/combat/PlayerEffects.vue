<script setup lang="ts">
import { computed } from 'vue'
import { EffectAction } from '../proto/gen/mmk_pb'
import { useEffectName } from './useEffectName'
import { useCombatStore } from '../stores/combat'
import type { EncounterData } from './client'
import { clock, strings } from './i18n'

const props = defineProps<{ data: EncounterData; actor: string; analysis?: boolean }>()
defineEmits<{ close: []; reset: [] }>()
const store = useCombatStore()
const t = computed(() => strings[store.locale])
const players = computed(() => new Map(props.data.stats.players.map(p => [p.instanceId, p.playerName])))
function label(id: string | null) {
  if (id == null) return '—'
  if (!players.value.has(id) && id !== props.actor) return 'ID ' + id
  return [store.aliases(id).name, players.value.get(id)].filter(Boolean).join(' ')
}
const rows = computed(() => {
  const targets = new Set([props.actor])
  for (const point of props.data.points) {
    if (point.kind === 'hit' && point.playerInstanceId === props.actor && point.directTargetInstanceId)
      targets.add(point.directTargetInstanceId)
  }
  const counts = new Map<string, number>()
  const first = BigInt(props.data.encounter.firstTsNs)
  const result = []
  for (const e of props.data.effects) {
    if (!targets.has(e.targetInstanceId) && e.casterInstanceId !== props.actor) continue
    const key = e.targetInstanceId + '/' + e.instanceId
    const previous = counts.get(key)
    counts.delete(key)
    const update = e.action === EffectAction.UPDATE
    const end = e.action === EffectAction.END
    if (!end && !update && e.action !== EffectAction.APPLY) continue
    if (!end && e.stacks != null) counts.set(key, e.stacks)
    const elapsed = BigInt(e.tsNs) - first
    result.push({
      order: e.ingestOrder,
      time: clock(elapsed) + '.' + String(elapsed / 1_000_000n % 1000n).padStart(3, '0'),
      effect: e.effectId,
      event: end ? t.value.endedEffect : update ? t.value.updatedEffect : t.value.appliedEffect,
      count: end || e.stacks == null ? '—' : update && previous != null && previous !== e.stacks
        ? previous + ' → ' + e.stacks : e.stacks,
      target: label(e.targetInstanceId),
      caster: label(e.casterInstanceId),
    })
  }
  return result
})
const effectName = useEffectName(() => props.data, () => rows.value.map(row => row.effect))
</script>

<template>
  <section class="card effects" :class="analysis ? 'casting' : 'skills'">
    <div class="heading">
      <h2>{{ t.effectChanges }} · {{ rows.length }}</h2>
      <span class="truncate" :style="{color:store.aliases(actor).color}">{{ label(actor) }}</span>
      <button v-if="!store.personal || analysis" class="reset" @click="$emit('reset')">{{ t.restore }}</button>
      <button class="ml-auto" @click="$emit('close')">{{ analysis ? t.castTrack : t.skills }}</button>
    </div>
    <div :key="actor" class="list" tabindex="0" :aria-label="t.effectChanges">
      <p>{{ t.effectScope }}</p>
      <table v-if="rows.length">
        <thead>
          <tr><th>{{ t.time }}</th><th>{{ t.effect }}</th><th>{{ t.event }}</th><th>{{ t.stacks }}</th><th>{{ t.target }}</th><th>{{ t.caster }}</th></tr>
        </thead>
        <tbody>
          <tr v-for="row in rows" :key="row.order">
            <td>{{ row.time }}</td><td>{{ row.effect == null ? '—' : effectName(row.effect) }}</td><td>{{ row.event }}</td>
            <td>{{ row.count }}</td><td>{{ row.target }}</td><td>{{ row.caster }}</td>
          </tr>
        </tbody>
      </table>
      <div v-else class="empty">{{ t.noChanges }}</div>
    </div>
  </section>
</template>

<style scoped>
.list { overflow:auto; max-height:45vh; font-variant-numeric:tabular-nums }
.analysis .list { max-height:none }
p { padding:4px var(--pad); color:var(--colors-stone-400) }
table { width:100%; text-align:center; table-layout:fixed; overflow-wrap:anywhere }
thead { position:sticky; top:0; background:var(--colors-stone-800); height:var(--th) }
th:first-child { width:9.5ch }
th:nth-child(2) { width:27% }
td,th { padding:2px }
td { height:var(--row); border-bottom:1px solid var(--colors-stone-700) }
td:first-child { color:var(--colors-stone-400) }
td:nth-child(2) { color:var(--colors-yellow-200) }
</style>
