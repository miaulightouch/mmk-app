<script setup lang="ts">
import { computed, ref, watch, onMounted, onUnmounted } from 'vue'
import { targetKey, type EncounterData, type PlayerStats } from './client'
import { clock, formatSummary, strings } from './i18n'
import { buckets, intervals, percent, type Strike } from './trends'
import { useCombatStore } from '../stores/combat'
import Timeline from './Timeline.vue'
import DamageTable from './DamageTable.vue'
import CastTable from './CastTable.vue'
import PlayerEffects from './PlayerEffects.vue'
import PlayerComparison from './PlayerComparison.vue'

const props = defineProps<{ data: EncounterData; personal?: boolean; analysis?: boolean }>()
defineEmits<{ inspect: [id: string] }>()
const store = useCombatStore()
const t = computed(() => strings[store.locale])
const root = ref<HTMLElement>()
let observer: ResizeObserver | undefined
onMounted(() => {
  if (!root.value || props.analysis || typeof ResizeObserver === 'undefined') return
  observer = new ResizeObserver(() => {
    const list = root.value?.querySelector<HTMLElement>('.ranking .list')
    root.value?.style.setProperty('--scrollbar', (list ? list.offsetWidth - list.clientWidth : 0) + 'px')
  })
  observer.observe(root.value)
})
onUnmounted(() => observer?.disconnect())
const count = ref(3)
const step = ref(10)
const filter = ref<string | null>(null)
const pair = ref<[string, string] | null>(null)
const hover = ref<string | null>(null)
const chart = ref<InstanceType<typeof Timeline>>()
const stats = computed(() => props.data.stats)
const self = computed(() => stats.value.players.find(p => p.instanceId === props.data.localInstanceId))
const summary = computed(() => props.personal ? self.value : stats.value)
const partyOnly = ref(false)
const hasParty = computed(() => !props.analysis && !props.personal && !!stats.value.ranking?.length)
const party = computed(() => hasParty.value && partyOnly.value)
watch(hasParty, available => { if (!available) partyOnly.value = false })
const ranking = computed(() => party.value ? stats.value.ranking! : stats.value.players)
const actor = computed(() => props.personal ? props.data.localInstanceId : filter.value)
const effects = ref(false)
watch(actor, id => { if (!id) effects.value = false })
const skills = computed(() => stats.value.skills.filter(s =>
  (!props.personal && actor.value === null) || s.instanceId === actor.value))
const total = computed(() => actor.value ? stats.value.players.find(p => p.instanceId === actor.value)?.damage ?? null
  : stats.value.damage)
const breakdown = computed(() => {
  const id = pair.value ? null : actor.value
  if (props.personal && !id) return ""
  const rows = id ? ranking.value.filter(p => p.instanceId === id)
    : party.value ? ranking.value : [stats.value]
  if (!rows.length) return ''
  const t1 = t.value
  const pets = (stats.value.companions ?? []).filter(p =>
    (!id || p.ownerInstanceId === id) && (!party.value || p.party && p.ownerInstanceId))
  const skillHits = props.data.points.filter(p => p.kind === 'hit' && p.skillId != null &&
    (!party.value || p.partyMember) && (!id || p.playerInstanceId === id)).length
  const hits = rows.reduce((sum, r) => sum + r.hits, 0)
  const parts = [t1.hit + ' ' + hits, t1.noSkill + ' ' + Math.max(0,hits - skillHits)]
  if (pair.value) parts.unshift(t1.everyone)
  if (!id && !party.value && stats.value.unattributed?.hits)
    parts.push(t1.noPlayer + ' ' + stats.value.unattributed.hits)
  if (pets.length) {
    const damage = pets.reduce((n,p) => n + BigInt((party.value ? p.party?.damage : p.damage) ?? 0), 0n)
    parts.push(t1.petShare + ' ' + damage.toLocaleString(store.locale))
  }
  for (const [key, label] of [['shieldAbsorbed', t1.shield], ['estimatedDamage', t1.includedEstimate]] as const) {
    if (rows.some(r => r[key] != null))
      parts.push(label + ' ' + rows.reduce((n,r) => n + BigInt(r[key] ?? 0), 0n).toLocaleString(store.locale))
  }
  return parts.join(' · ')
})
const encounterKey = computed(() => {
  const { target, firstTsNs, firstIngestOrder } = props.data.encounter
  return [targetKey(target), firstTsNs, firstIngestOrder].join('/')
})
function compare() {
  const left = ranking.value.find(p => p.instanceId === filter.value)?.instanceId ?? ranking.value[0]?.instanceId
  const right = ranking.value.find(p => p.instanceId !== left)?.instanceId
  if (left && right) {
    pair.value = [left, right]
    hover.value = null
  }
}
watch(encounterKey, () => { effects.value = false; pair.value = filter.value = hover.value = null })
const first = computed(() => BigInt(props.data.encounter.firstTsNs))
const stop = computed(() => BigInt(props.data.endNs ?? props.data.points.at(-1)?.tsNs ?? first.value))
const activeRange = computed(() => store.selection || store.recent ? props.data.range : null)
watch(() => props.personal, () => { filter.value = hover.value = null })
watch([ranking, effects, party], ([rows, open, partyOnly]) => {
  // A range can have effects on the selected player without a hit to rank.
  if (open && !partyOnly && props.data.range) return
  if (!rows.some(p => p.instanceId === filter.value)) filter.value = null
})

const series = computed(() => {
  const data = props.data
  if (!data.durationNs || !data.endNs || BigInt(data.durationNs) <= 0n) return []
  const people = props.personal ? (self.value ? [self.value] : [])
    : pair.value ? ranking.value.filter(p => pair.value!.includes(p.instanceId))
    : ranking.value.slice(0, count.value)
  const byId = new Map(people.map(p => [p.instanceId, [] as Strike[]]))
  for (const point of data.points) {
    if (point.kind !== 'hit' || !point.playerInstanceId || (party.value && !point.partyMember)) continue
    byId.get(point.playerInstanceId)?.push(point)
  }
  return people.flatMap(p => {
    const id = p.instanceId
    const hits = byId.get(id)!
    if (!hits.length || hits.length !== p.hits || p.dps === null) return []
    const points = buckets(hits, BigInt(data.startNs), stop.value, step.value)
    return [{ id, color: store.aliases(id).color, points }]
  })
})

const cards = computed(() => {
  const m = summary.value
  const text = t.value
  const ns = props.data.durationNs
  const observed = m?.rapid != null
  return [
    [props.personal ? text.myDps : text.allDps, formatSummary(m?.dps ?? null, true, store.locale), m?.dps],
    [text.damage, formatSummary(m?.damage != null ? Number(m.damage) : null, true, store.locale), m?.damage],
    [text.critical, percent(m?.critical ?? null)],
    [observed ? text.strongShort : text.combo, percent((observed ? m?.strong : m?.combo) ?? null)],
    [observed ? text.rapid : text.pursuit, percent((observed ? m?.rapid : m?.followUp) ?? null)],
    [text.battle, ns ? clock(BigInt(ns)) : '—'],
  ] as const
})

// Both tables share the width required by the widest number or heading.
// Decimal digits are tabular. The name / damage bar takes the remainder.
const columns = computed(() => {
  const widths = [0, 0, 0, 0]
  function measure(row: PlayerStats) {
    const values = [
      formatSummary(row.dps, true, store.locale), percent(row.critical),
      percent(row.rapid != null ? row.strong : row.combo), percent(row.rapid ?? row.followUp),
    ]
    values.forEach((s, i) => { widths[i] = Math.max(widths[i]!, s.length + (/[萬万億]/.test(s) ? 1 : 0)) })
  }
  ranking.value.forEach(measure)
  skills.value.forEach(measure)
  return { '--metrics': widths.map((n,i) =>
    'max(' + (i ? 3.65 : 2.4) + 'em,' + (n + .6) + 'ch)').join(' ') }
})
</script>

<template>
  <div ref="root" class="battle" :class="{ analysis, personal }" :style="columns">
    <section class="summary card cards">
      <div v-for="[label, value, full] in cards" :key="label">
        <b>{{ label }}</b><strong :title="full != null ? String(full) : undefined">{{ value }}</strong>
      </div>
    </section>
    <section class="card chart">
      <div class="heading">
        <h2>DPS</h2>
        <button v-if="hasParty" data-testid="party-only" :aria-pressed="party"
                @click="partyOnly = !partyOnly">{{ party ? t.everyone : t.party }}</button>
        <select v-if="!personal && !pair" v-model.number="count" :aria-label="t.lineCount">
          <option v-for="n in 10" :key="n" :value="n">{{ t.top(n) }}</option>
        </select>
        <select v-if="analysis" v-model.number="step" :aria-label="t.interval">
          <option v-for="n in intervals" :key="n" :value="n">{{ n / 10 }} {{ t.seconds }}</option>
        </select>
        <small class="attribution" :title="breakdown">{{ breakdown }}</small>
        <div class="tools">
          <button v-if="store.position !== null || chart?.plot.following === false" @click="chart?.latest()">{{ t.latest }}</button>
          <button v-else :aria-pressed="!activeRange" @click="store.select(null)">{{ t.all }}</button>
          <button :aria-pressed="store.recent" @click="store.lastThirty()">{{ t.recent }}</button>
          <button :disabled="!activeRange" @click="store.select(null)">{{ t.reset }}</button>
        </div>
      </div>
      <Timeline ref="chart" :key="data.encounter.firstIngestOrder" :first="first" :head="data.axisEndNs ? BigInt(data.axisEndNs) : stop"
                :curves="series" :fit="analysis" :highlight="hover" :locale="store.locale"
                :trend="[]" :casts="false" :selection="activeRange"
                @select="store.select" @latest="store.latest" />
      <span v-if="!series.length" class="empty">{{ personal && !data.localInstanceId ? t.noSelf : '—' }}</span>
    </section>
    <PlayerComparison v-if="pair" v-model="pair" :stats="stats" @close="pair = null"/>
    <template v-else>
      <DamageTable v-if="!personal" :rows="ranking" :companions="stats.companions" :encounter-key="encounterKey" :analysis="analysis" :party="party" :total="party ? ranking.reduce((sum,r) => sum + BigInt(r.damage ?? 0), 0n).toString() : stats.damage"
                   :highlight="hover" :filter="filter" @hover="hover = $event" @filter="filter = $event">
        <button v-if="analysis && ranking.length > 1" data-testid="compare" @click="compare">{{ t.compare }}</button>
      </DamageTable>
      <PlayerEffects v-if="actor && effects" :data="data" :actor="actor" :analysis="analysis"
                     @close="effects = false" @reset="filter = null"/>
      <CastTable v-else-if="analysis" :data="data" :filter="filter" :total="total" :skills="skills"
                 @reset="filter = null" @inspect="$emit('inspect', $event)">
        <button v-if="actor" data-testid="show-effects" @click="effects = true">{{ t.effectChanges }}</button>
      </CastTable>
      <DamageTable v-else :encounter-key="encounterKey" :rows="skills" :total="total" :highlight="hover" :filter="filter" skill
                   @hover="hover = $event" @filter="filter = $event">
        <button v-if="actor" data-testid="show-effects" @click="effects = true">{{ t.effectChanges }}</button>
      </DamageTable>
    </template>
  </div>
</template>

<style>
.attribution { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; color:var(--colors-yellow-200); min-width:0 }
.battle {
  --col:6px; --row:32px; --th:24px; --title:30px; --font:11px;
  display:grid; flex:1 0 auto; gap:var(--gap); grid-template-columns:minmax(0,1fr);
  grid-template-rows:auto minmax(186px,1fr) auto auto; min-width:0
}
.battle .card { display:flex; flex-direction:column; min-width:0; min-height:0; background:var(--colors-stone-900); border-radius:7px; border:1px solid var(--colors-stone-700) }
.battle .heading { display:flex; flex:none; align-items:center; gap:var(--gap); height:var(--title); padding-inline:var(--pad); white-space:nowrap; font-size:var(--small) }
.battle .heading h2 { font-weight:700; font-size:1.1em }
.battle :is(.casting,.skills) .heading :is(h2,small,a) { overflow:hidden; text-overflow:ellipsis }
.battle .heading small { color:var(--colors-stone-400); font-size:1em }
.battle .heading button, .battle select { color:var(--colors-yellow-400); padding:1px 3px; border-radius:4px; background:var(--colors-stone-800) }
.battle .tools { margin-left:auto; display:flex; gap:2px }
.battle .tools [aria-pressed=true] { color:var(--colors-stone-950); background:var(--colors-yellow-400) }
.battle .summary { grid-column:1/-1; display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); padding-block:6px; row-gap:4px; font-size:var(--font) }
.battle .summary div { padding-inline:var(--pad); display:flex; gap:2px; align-items:center; justify-content:space-between; min-width:0 }
.battle .summary div:not(:nth-child(3n+1)) { border-left:1px solid var(--colors-stone-700) }
.battle .summary strong { font-size:1.18em; font-weight:600; overflow-wrap:anywhere }
.battle .summary div:first-child strong { color:var(--colors-yellow-400) }
.battle .chart { position:relative; padding-bottom:var(--gap); padding-right:5px }
.battle .empty { color:var(--colors-stone-400); margin:auto; padding:var(--pad); text-align:center }
.battle .chart .empty { position:absolute; inset:50% 0 auto; pointer-events:none }
.battle .plot { min-height:0 }
.battle.personal { grid-template-rows:auto minmax(186px,1fr) auto }
.battle .skills { grid-column:1/-1 }
.battle .list { scrollbar-width:thin; font-size:var(--font); min-height:0 }
.battle .ranking .list, .battle .casting .list { overflow:auto; overscroll-behavior:contain; scrollbar-gutter:stable }
.battle .ranking .list { height:calc(var(--th) + 6 * var(--row)) }
.battle .tr { display:grid; width:100%; gap:var(--col); padding:0 var(--pad); align-items:center; text-align:right; white-space:nowrap; height:var(--rh,var(--row)); box-shadow:inset 0 -1px var(--colors-stone-700) }
.battle .tr > :first-child { text-align:left }
.battle .thead { height:var(--th); background:var(--colors-stone-800); font-weight:600; position:sticky; top:0; z-index:1 }
.battle .tr:hover:not(.thead), .battle .linked { background:color-mix(in srgb,var(--actor) 11%,transparent) }
.battle .linked { border-left:2px solid var(--actor) }
@media(min-width:600px) { .battle { --col:8px; --font:12px } }
@media(min-width:768px) and (min-height:600px) { .battle { --col:12px; --font:13px; --row:37px; --th:28px; --title:36px } }
@media(min-width:1280px) and (min-height:600px) { .battle { --col:16px; --font:14px; --row:40px; --title:40px } }
@media(min-width:1600px) and (min-height:600px) { .battle { --col:20px; --font:16px; --row:46px; --title:44px } }
@media(min-width:760px) and (orientation:landscape) {
  .battle:not(.personal) { grid-template-columns:minmax(0,1.15fr) minmax(350px,1fr); grid-template-rows:auto minmax(190px,1fr) auto }
  .battle:not(.analysis) .ranking .list { flex:1 1 0px; height:0; contain:size }
  .battle:not(.analysis) .chart { min-height:clamp(190px,33vh,400px) }
}
@media(min-width:1051px), (min-width:720px) and (max-height:540px) {
  .battle .summary { grid-template-columns:repeat(6,minmax(0,1fr)) }
  .battle .summary div:nth-child(4) { border-left:1px solid var(--colors-stone-700) }
}
.battle.analysis:not(.personal) {
  --row:clamp(24px,4.05vh,45px); --th:clamp(23px,3vh,32px); --title:clamp(29px,4.5vh,45px);
  --col:clamp(4px,.6vw,12px); --space:calc(6 * var(--row));
  grid-template-columns:minmax(0,1fr) minmax(0,1.13fr); grid-template-rows:auto minmax(0,1fr) auto;
  flex:1; min-height:0
}
.battle.analysis .chart { grid-column:1/-1 }
.battle.analysis .ranking { --goal:max(30px,2.1em); --rows:max(4,round(down,var(--space)/var(--goal),1)); --rh:calc(var(--space)/var(--rows)) }
.battle.analysis .ranking .list { height:calc(var(--th) + var(--space)) }
.battle.analysis .casting .list { height:calc(var(--th) + 6 * var(--row)) }
@media(max-width:1050px) and (min-height:541px) {
  .battle.analysis:not(.personal) {
    grid-template-columns:minmax(0,1fr); grid-template-rows:auto minmax(0,1fr) auto auto;
    --row:clamp(21px,3.38vh,41px); --th:clamp(19px,2.65vh,31px);
    --title:clamp(26px,3.55vh,43px); --space:calc(4 * var(--row))
  }
}
@media(max-width:700px),(max-height:540px) { .battle.analysis .ranking { --goal:max(26px,1.85em) } }
@media(max-height:715px) and (min-height:541px) {
  .battle.analysis:not(.personal) { --row:clamp(18px,3.16vh,23px); --title:24px; --th:18px }
  .battle.analysis .summary { padding-block:2px; row-gap:1px }
}
@media(max-height:540px) {
  .battle.analysis:not(.personal) { grid-template-columns:repeat(2,minmax(0,1fr)); grid-template-rows:minmax(0,1fr) auto; --row:clamp(16px,4.7vh,25px); --title:23px; --th:18px; --space:calc(4 * var(--row)); --font:11px }
  .battle.analysis .summary { display:none }
  .battle.analysis .chart { grid-column:1 }
  .battle.analysis .casting { grid-column:2; grid-row:1/3 }
  .battle.analysis .casting .list { flex:1; --rh:calc((100% - var(--th)) / 6) }
}
</style>
