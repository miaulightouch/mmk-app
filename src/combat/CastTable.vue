<script setup lang="ts">
import { computed } from 'vue'
import { useCombatStore } from '../stores/combat'
import { clock, formatSummary, strings } from './i18n'
import type { EncounterData, Stats } from './client'
import { ratio, percent } from './trends'

const props = defineProps<{ data: EncounterData; filter: string | null; total: string | null; skills: Stats['skills'] }>()
defineEmits<{ reset: []; inspect: [id: string] }>()
const store = useCombatStore()
const t = computed(() => strings[store.locale])
const duration = computed(() => BigInt(props.data.durationNs ?? 0))
const rows = computed(() => {
  const map = new Map<string, {
    id: string; player: string | null; skillId: string
    damage: string | null; hit?: string; casts: { order: string; position: number }[]
    name?: string; icon?: string; slot?: number
  }>()
  for (const skill of props.skills) {
    const id = skill.instanceId + '/' + skill.skillId
    map.set(id, { id, player: skill.instanceId, skillId: skill.skillId, damage: skill.damage, casts: [],
      name: skill.skillName, icon: skill.skillIcon, slot: skill.slot })
  }
  const start = BigInt(props.data.startNs)
  const length = duration.value || BigInt(props.data.points.at(-1)?.tsNs ?? start) - start
  for (const p of props.data.points) {
    if (props.filter && p.playerInstanceId !== props.filter) continue
    const actor = p.playerInstanceId
    if (p.kind === 'hit') {
      const row = map.get(actor + '/' + p.skillId)
      if (row) row.hit ??= p.hitId
      continue
    }
    const id = (actor ?? '?' + p.casterInstanceId) + '/' + p.skillId
    if (!map.has(id)) map.set(id, { id, player: actor, skillId: p.skillId, damage: null, casts: [] })
    const position = length ? Number(BigInt(p.tsNs) - start) / Number(length) : 0
    map.get(id)!.casts.push({ position, order: p.ingestOrder })
  }
  return Array.from(map.values())
})
const count = computed(() => rows.value.reduce((sum,r) => sum + r.casts.length,0))
</script>

<template>
  <section class="card casting">
    <div class="heading">
      <h2>{{ t.castTrack }}</h2>
      <template v-if="filter">
        <span :style="{color:store.aliases(filter).color}">{{ store.aliases(filter).name }}</span>
        <button @click="$emit('reset')">{{ t.restore }}</button>
      </template>
      <slot/>
      <small class="ml-auto">{{ t.skillCast }} {{ count }}</small>
    </div>
    <div class="list" tabindex="0" :aria-label="t.castTrack">
      <div class="tr thead">
        <span>{{ t.skill }}</span><span class="flex justify-between"><span>00:00</span>{{ duration ? clock(duration) : '—' }}</span>
        <span>{{ t.count }}</span><span>{{ t.damage }}</span><span>{{ t.share }}</span>
      </div>
      <button v-for="r in rows" :key="r.id" class="tr" :data-damage="r.damage"
              :style="{ '--actor': r.player ? store.aliases(r.player).color : 'var(--colors-stone-400)' }"
              :title="(r.player ? store.aliases(r.player).name : t.unknown) + ' · ' + (r.name ?? t.skill + ' #' + r.skillId)"
              :aria-disabled="!r.hit" @click="r.hit && $emit('inspect',r.hit)">
        <span class="skill">{{ r.slot ?? '—' }} <img v-if="r.icon" :src="r.icon" alt=""><span v-else>?</span> {{ r.name ?? t.skill + ' #' + r.skillId }}</span>
        <span class="track"><i v-for="c in r.casts" :key="c.order" :style="{left:'min(calc(100% - 2px),' + c.position * 100 + '%)'}"/></span>
        <span>{{ r.casts.length }}</span>
        <span :title="r.damage ?? undefined">{{ formatSummary(r.damage != null ? Number(r.damage) : null, true, store.locale) }}</span>
        <span>{{ percent(ratio(r.damage,total)) }}</span>
      </button>
      <div v-if="!rows.length" class="empty">{{ t.noCasts }}</div>
    </div>
  </section>
</template>

<style scoped>
.tr { grid-template-columns:minmax(0,1fr) minmax(0,1.6fr) 2.6em 5.8em 4em }
.skill { color:var(--actor); font-weight:600; overflow:hidden; text-overflow:ellipsis }
img { display:inline-block; width:1.3em }
.track { position:relative; height:1.18em; background:repeating-linear-gradient(to right,var(--colors-stone-700) 0 1px,transparent 1px 16.66%), var(--colors-stone-950); overflow:hidden }
.track i { position:absolute; top:1px; bottom:1px; width:3px; background:var(--actor) }
@media(max-width:730px),(max-height:540px) {
  .tr { grid-template-columns:6.5em minmax(0,1fr) 2.5em 5em 3.7em; gap:3px }
}
</style>
