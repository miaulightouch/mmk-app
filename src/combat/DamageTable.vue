<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { useCombatStore } from '../stores/combat'
import { formatSummary, strings } from './i18n'
import type { CompanionStats, PlayerStats, Stats } from './client'
import { percent, ratio } from './trends'

const props = defineProps<{
  encounterKey?: string; skill?: boolean; party?: boolean; analysis?: boolean
  rows: (PlayerStats | Stats['skills'][number])[]
  companions?: CompanionStats[]
  total: string | null
  filter: string | null
  highlight: string | null
}>()
defineEmits<{ filter: [id: string | null]; hover: [id: string | null] }>()
const store = useCombatStore()
const t = computed(() => strings[store.locale])
const title = computed(() => props.skill ? t.value.skills : props.analysis ? t.value.rank : t.value.ranking)
const observed = computed(() => props.rows.some(r => r.rapid != null))
const tooltip = ref<string | null>(null)
const expandedOwner = ref<string | null>(null)
const companions = computed(() => {
  const groups = new Map<string | null, CompanionStats[]>()
  for (const pet of props.companions ?? []) {
    if (props.party && (!pet.ownerInstanceId || !pet.party)) continue
    const rows = groups.get(pet.ownerInstanceId) ?? []
    rows.push(props.party ? { ...pet, ...pet.party } : pet)
    groups.set(pet.ownerInstanceId, rows)
  }
  return groups
})
const unknown = computed(() => companions.value.get(null) ?? [])
const duplicates = computed(() => {
  const seen = new Set<string>()
  const repeat = new Set<string>()
  for (const row of props.rows) {
    if (!row.playerName) continue
    if (seen.has(row.playerName)) repeat.add(row.playerName)
    seen.add(row.playerName)
  }
  return repeat
})
const formatted = computed(() => props.rows.map(r => {
  const actor = store.aliases(r.instanceId)
  const name = !r.playerName ? actor.name : duplicates.value.has(r.playerName)
    ? actor.name + ' ' + r.playerName : r.playerName
  const skill = 'skillId' in r ? r : null
  const enhancement = skill?.enhancementLevel == null ? null : '+' + skill.enhancementLevel
  const label = enhancement ? t.value.skillEnhancement + ' ' + enhancement : null
  const rowName = skill ? skill.skillName ?? t.value.skill + ' #' + skill.skillId : name
  return {
    key: [props.encounterKey, r.instanceId, skill?.skillId].join('/'),
    pets: companions.value.get(r.instanceId),
    ...r, actor, skill, name: rowName, enhancement, label,
    title: [name, rowName, label].filter(Boolean).join(' · '),
    owner: name, share: percent(ratio(r.damage,props.total)),
    width: percent(ratio(r.damage,props.rows[0]?.damage ?? null) ?? 0),
  }
}))
watch(formatted, rows => {
  if (!rows.some(r => r.key === expandedOwner.value && r.pets?.length))
    expandedOwner.value = null
  if (props.skill && store.expandedSkill && !rows.some(r => r.key === store.expandedSkill))
    store.expandedSkill = null
}, { immediate: true })

onBeforeUnmount(() => {
  // Keep the identity only during a seek, when the previous slice is hidden.
  if (props.skill && store.encounter) store.expandedSkill = null
})

function exact(value: string | null) {
  return value == null ? '—' : BigInt(value).toLocaleString(store.locale)
}
</script>

<template>
  <section class="card" :class="skill ? 'skills' : 'ranking'" :data-testid="skill ? 'skills' : 'ranking'">
    <div class="heading">
      <h2>{{ title }}</h2>
      <small v-if="!skill">{{ rows.length }} {{ t.people }} {{ party ? '· ' + t.party : '' }}</small>
      <small v-if="analysis" class="help ml-auto">{{ t.filter }}</small>
      <slot/>
      <template v-if="skill">
        <template v-if="filter">
          <span :style="{ color: store.aliases(filter).color }">{{ store.aliases(filter).name }}</span>
          <button class="reset" @click="$emit('filter', null)">{{ t.restore }}</button>
        </template>
        <RouterLink class="ml-auto text-yellow-400" to="/analysis">{{ t.analysis }} →</RouterLink>
      </template>
    </div>
    <div class="list" :tabindex="skill ? undefined : 0" :aria-label="title" role="table">
      <div class="tr thead" role="row">
        <span>{{ skill ? t.skill : t.actor }}</span><span v-if="analysis" class="amount">{{ t.damage }}</span>
        <span>DPS</span><span>{{ t.critical }}</span>
        <span>{{ observed ? t.strongShort : t.combo }}</span><span>{{ observed ? t.rapid : t.pursuit }}</span>
      </div>
      <template v-for="r in formatted" :key="r.key">
        <div role="row"
             :data-player="r.instanceId" :data-damage="r.damage" :style="{ '--actor': r.actor.color }"
             class="tr" :class="{ linked: highlight === r.instanceId || (!skill && filter === r.instanceId) }"
             @mouseenter="$emit('hover', r.instanceId)" @mouseleave="$emit('hover', null)">
          <div class="identity">
            <button v-if="r.skill" class="toggle" :title="r.title" :aria-label="r.title"
                    :aria-expanded="store.expandedSkill === r.key"
                    @click="store.expandedSkill = store.expandedSkill === r.key ? null : r.key">
              <span aria-hidden="true" class="text-yellow-400">{{ store.expandedSkill === r.key ? '▾' : '▸' }}</span>
              <span>{{ r.skill.slot ?? '—' }}</span>
              <span class="icon"><img v-if="r.skill.skillIcon" :src="r.skill.skillIcon" alt=""><span v-else>?</span></span>
              <span class="name">{{ r.name }}</span>
              <span v-if="r.enhancement" class="enhancement text-yellow-400">{{ r.enhancement }}</span>
            </button>
            <button v-else class="icon job" :aria-label="t.job + ' · ' + (r.jobName ?? t.unknown)"
                    @focus="tooltip = r.instanceId" @blur="tooltip = null"
                    @mouseenter="tooltip = r.instanceId" @mouseleave="tooltip = null"
                    @keydown.esc="tooltip = null" @click="tooltip = r.instanceId">
              <img v-if="r.jobIcon" :src="r.jobIcon" alt=""><span v-else>?</span>
            </button>
            <span v-if="!skill && tooltip === r.instanceId" role="tooltip" @click="tooltip = null">{{ t.job }} · {{ r.jobName ?? t.unknown }}</span>
            <button v-if="r.pets?.length" class="pet-toggle text-yellow-400" :aria-label="r.name + ' · ' + t.petShare"
                    :aria-expanded="expandedOwner === r.key" @click="expandedOwner = expandedOwner === r.key ? null : r.key">
              {{ expandedOwner === r.key ? '▾' : '▸' }}{{ r.pets.length }}
            </button>
            <button v-if="!skill" class="name" :title="r.name + ' · ' + r.actor.name" :aria-pressed="filter === r.instanceId"
                    @click="$emit('filter', r.instanceId)">{{ r.name }}</button>
            <small class="share" :title="r.damage ?? undefined">{{ r.share }}</small>
            <i :style="{width:r.width}"/>
          </div>
          <span v-if="analysis" class="amount" :title="r.damage ?? undefined">{{ formatSummary(r.damage != null ? Number(r.damage) : null, true, store.locale) }}</span>
          <span :title="r.dps?.toString()">{{ formatSummary(r.dps, true, store.locale) }}</span>
          <span>{{ percent(r.critical) }}</span>
          <span>{{ percent(observed ? r.strong : r.combo) }}</span>
          <span>{{ percent(observed ? r.rapid ?? null : r.followUp) }}</span>
        </div>
        <template v-if="expandedOwner === r.key">
          <div v-for="pet in r.pets" :key="pet.instanceId" role="row" class="skill-detail companion" :data-companion="pet.instanceId">
            <span>↳ {{ t.companion }} #{{ pet.instanceId }}</span>
            <span>{{ t.amount }} {{ exact(pet.damage) }}</span>
            <span>{{ t.hit }} {{ pet.hits }}</span>
            <span>DPS {{ formatSummary(pet.dps, true, store.locale) }}</span>
          </div>
        </template>
        <div v-if="r.skill && store.expandedSkill === r.key" role="row">
          <div class="skill-detail" role="cell" aria-colspan="5">
            <span :style="{ color: r.actor.color }">{{ r.owner }}</span>
            <span v-if="r.label">{{ r.label }}</span>
            <span>{{ t.amount }} {{ exact(r.damage) }}</span>
            <span v-if="r.estimatedDamage != null">{{ t.includedEstimate }} {{ exact(r.estimatedDamage) }}</span>
            <span>{{ t.hit }} {{ r.hits }}</span>
            <span v-if="r.shieldAbsorbed != null">{{ t.shield }} {{ exact(r.shieldAbsorbed) }}</span>
            <span v-if="observed">{{ t.critical }} {{ percent(r.critical) }}</span>
            <span>{{ t.strong }} {{ percent(r.strong) }}</span>
            <span v-if="observed">{{ t.rapid }} {{ percent(r.rapid ?? null) }}</span>
          </div>
        </div>
      </template>
      <div v-for="pet in unknown" :key="pet.instanceId" role="row" class="skill-detail companion" :data-companion="pet.instanceId">
        <span>{{ t.companion }} #{{ pet.instanceId }} · {{ t.unknownOwner }}</span>
        <span>{{ t.amount }} {{ exact(pet.damage) }}</span>
        <span>{{ t.hit }} {{ pet.hits }}</span>
        <span>DPS {{ formatSummary(pet.dps, true, store.locale) }}</span>
      </div>
      <div v-if="!rows.length && !unknown.length" class="empty">{{ skill ? t.noSkills : t.noRanking }}</div>
    </div>
  </section>
</template>

<style scoped>
.tr { grid-template-columns:minmax(0,1fr) var(--metrics) }
.analysis .tr { grid-template-columns:minmax(0,1fr) 6.5em var(--metrics) }
.identity { display:flex; align-items:center; gap:.33em; position:relative; color:var(--actor); min-width:0; height:100%; padding-bottom:2px }
.name { font-weight:600; text-align:left; overflow:hidden; text-overflow:ellipsis; max-width:12em; min-width:0; white-space:nowrap }
.share { color:var(--colors-stone-100); margin-left:auto; font-size:.9em }
.identity i { position:absolute; left:0; bottom:1px; height:3px; background:currentColor; border-radius:2px }
.icon { width:1.52em; height:1.52em; max-height:calc(var(--rh,var(--row)) - 4px); display:grid; place-items:center; background:color-mix(in srgb,currentColor 14%,transparent); border-radius:4px; flex:none }
.icon img { max-height:1.5em }
[role=tooltip] { position:absolute; left:1.8em; color:var(--colors-stone-100); background:var(--colors-stone-950); padding:2px 5px; border-radius:4px; border:1px solid var(--colors-stone-700); z-index:1 }
.skills .list { padding-right:var(--scrollbar,0px) }
.skills .thead { z-index:2 }
.pet-toggle { flex:none; padding:0 .25em; border-radius:3px; background:var(--colors-stone-800) }
.companion { border-bottom:1px solid var(--colors-stone-700); font-variant-numeric:tabular-nums }
.enhancement { flex:none; white-space:nowrap }
.toggle { display:flex; align-items:center; gap:.33em; min-width:0; height:100%; flex:1 }
.skill-detail { display:flex; flex-wrap:wrap; gap:.3em 1.2em; padding:.6em var(--pad); background:var(--colors-stone-800); overflow-wrap:anywhere }
@media(max-width:730px),(max-height:540px) {
  .analysis .amount,.help { display:none }
  .analysis .tr { grid-template-columns:minmax(0,1fr) var(--metrics) }
}
</style>
