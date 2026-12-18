<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { HitFlag } from '../proto/gen/mmk_pb'
import { useEffectName } from './useEffectName'
import { useCombatStore } from '../stores/combat'
import { clock, formatSummary, strings } from './i18n'
import { targetKey, type EncounterData } from './client'
import type { Strike } from './trends'

const props = defineProps<{ data: EncounterData; selected?: string }>()
const emit = defineEmits<{ select: [id: string] }>()
const store = useCombatStore()
const t = computed(() => strings[store.locale])
const actor = ref('')
watch(() => props.data.stats.players, players => {
  if (actor.value && !players.some(p => p.instanceId === actor.value)) actor.value = ''
})
const evidence = ref<HTMLElement>()
const first = computed(() => BigInt(props.data.encounter.firstTsNs))
const hits = computed(() => props.data.points.filter((p): p is Strike => p.kind === 'hit'))
const byId = computed(() => new Map(hits.value.map(p => [p.hitId,p])))
const visible = computed(() => hits.value.filter(p => !actor.value || p.playerInstanceId === actor.value))
const chosen = computed(() => visible.value.find(p => p.hitId === props.selected) ?? visible.value.at(-1))
const index = computed(() => chosen.value ? visible.value.indexOf(chosen.value) : -1)
const detail = computed(() => store.detail?.current.hitId === chosen.value?.hitId ? store.detail : null)
const effectName = useEffectName(() => props.data,
  () => detail.value?.observation?.active.map(layer => layer.effect) ?? [])
const zoom = ref<[bigint,bigint]>()
const encounterKey = computed(() => {
  const { target, firstTsNs, firstIngestOrder } = props.data.encounter
  return [targetKey(target), firstTsNs, firstIngestOrder].join('/')
})
watch([encounterKey, () => chosen.value?.hitId, () => props.data.version, () => props.data.playheadNs],
  ([key,id], [priorKey,priorId]) => {
    if (key !== priorKey || id !== priorId) {
      if (evidence.value) evidence.value.scrollTop = 0
      if (key !== priorKey || !chosen.value || (zoom.value &&
        (BigInt(chosen.value.tsNs) < zoom.value[0] || BigInt(chosen.value.tsNs) > zoom.value[1]))) {
        zoom.value = undefined
      }
    }
    if (!id) return store.clearDetail()
    if (id !== props.selected) emit('select',id)
    void store.inspectHit(id)
  }, { immediate: true })
onUnmounted(store.clearDetail)

function links(origin: boolean) {
  return (detail.value?.stacks ?? []).flatMap(stack => {
    const current = origin ? stack.destination : stack.source
    const related = origin ? stack.source : stack.destination
    const point = related && byId.value.get(related)
    if (!point || current !== chosen.value?.hitId || related === current) return []
    return [{ point, name: stack.name, count: stack.count }]
  })
}
const flags = computed(() => {
  const observed = detail.value?.current.observedFlags
  if (observed) return [
    observed.critical && t.value.critHit,
    observed.strong && t.value.strongHit,
    observed.rapid && t.value.rapidHit,
    observed.killed && t.value.kill,
    observed.breakOccurred && t.value.triggeredBreak,
  ].filter(Boolean).join(' · ') || t.value.noFlags
  const values = detail.value?.current.flags ?? []
  return [
    values.includes(HitFlag.CRITICAL) && t.value.critHit,
    values.includes(HitFlag.DEFENSE_BREAK) && t.value.armorBreak,
    values.includes(HitFlag.KILL) && t.value.kill,
  ].filter(Boolean).join(' · ')
})
const sources = computed(() => links(true))
const uses = computed(() => links(false))
const linked = computed(() => new Map([
  ...sources.value.map(r => [r.point.hitId,'origin'] as const),
  ...uses.value.map(r => [r.point.hitId,'destination'] as const),
]))
const points = computed(() => hits.value.filter(p =>
  !actor.value || p.playerInstanceId === actor.value || linked.value.has(p.hitId)))
const peak = computed(() => points.value.reduce((max,p) => Math.max(max,Number(p.damage)),1))
const extent = computed(() => zoom.value ?? [
  BigInt(props.data.startNs), BigInt(props.data.endNs ?? hits.value.at(-1)?.tsNs ?? props.data.startNs),
] as const)
const span = computed(() => extent.value[1] - extent.value[0] || 1n)
const plotted = computed(() => points.value.filter(p => BigInt(p.tsNs) >= extent.value[0] && BigInt(p.tsNs) <= extent.value[1]))
function x(hit: Strike) { return 100 * Number(BigInt(hit.tsNs) - extent.value[0]) / Number(span.value) + '%' }
function y(hit: Strike) { return 100 - Number(hit.damage) * 100 / peak.value + '%' }
function time(ts: string) {
  const ns = BigInt(ts) - first.value
  const part = String(ns % 1000000000n).padStart(9,'0').replace(/0+$/, '')
  return clock(ns) + (part ? '.' + part : '')
}
function skill(hit: Strike) {
  return hit.skillId ? t.value.candidate + ' #' + hit.skillId : t.value.unknown
}
function color(hit: Strike) {
  return hit.playerInstanceId ? store.aliases(hit.playerInstanceId).color : 'var(--colors-stone-400)'
}
function pick(hit?: Strike) {
  if (!hit) return
  if (actor.value && actor.value !== hit.playerInstanceId) actor.value = hit.playerInstanceId ?? ''
  if (zoom.value && !plotted.value.includes(hit)) zoom.value = undefined
  emit('select',hit.hitId)
}
function scale(event: WheelEvent) {
  const rect = (event.currentTarget as SVGElement).getBoundingClientRect()
  const center = Math.max(0,Math.min(1,(event.clientX - rect.left)/rect.width))
  const min = BigInt(props.data.startNs)
  const max = BigInt(props.data.endNs ?? hits.value.at(-1)?.tsNs ?? min)
  const width = BigInt(Math.max(1,Math.round(Number(span.value) * Math.exp(Math.max(-1,Math.min(1,event.deltaY * .002))))))
  if (width >= max - min) { zoom.value = undefined; return }
  const from = extent.value[0] + BigInt(Math.round(Number(span.value - width) * center))
  const left = from < min ? min : from + width > max ? max - width : from
  zoom.value = [left,left + width]
}
</script>

<template>
  <div class="single">
    <section class="graph">
      <div class="heading">
        <h2>{{ t.single }}</h2>
        <select v-model="actor" :aria-label="t.actor" @change="zoom = undefined">
          <option value="">{{ t.everyone }}</option>
          <option v-for="p in data.stats.players" :key="p.instanceId" :value="p.instanceId">
            {{ store.aliases(p.instanceId).name }} {{ p.playerName }}
          </option>
        </select>
        <span class="ml-auto"/>
        <span v-if="sources.length" class="text-cyan-300">● {{ t.origin }}</span>
        <span v-if="uses.length" class="text-purple-300">● {{ t.destination }}</span>
        <button @click="zoom = undefined">{{ t.all }}</button>
      </div>
      <div class="scatter plot" :aria-label="t.hitChart">
        <svg width="100%" height="100%" @wheel.prevent="scale">
          <defs>
            <marker v-for="link in ['origin','destination']" :id="link" :key="link" orient="auto" refX="10" refY="3" markerWidth="11" markerHeight="6">
              <path d="M0 0L6 3L0 6Z" :class="link === 'origin' ? 'fill-cyan-300' : 'fill-purple-300'"/>
            </marker>
          </defs>
          <g v-for="n in 5" :key="n">
            <line x1="0" x2="100%" :y1="(n-1)*25+'%'" :y2="(n-1)*25+'%'" stroke="currentColor" stroke-dasharray="3 4" opacity=".3"/>
            <text x="-5" :y="(n-1)*25+'%'" dy="4" text-anchor="end">{{ formatSummary(peak*(5-n)/4, true, store.locale) }}</text>
          </g>
          <text x="0" y="100%" dy="18">{{ time(String(extent[0])) }}</text>
          <text x="100%" y="100%" dy="18" text-anchor="end">{{ time(String(extent[1])) }}</text>
          <template v-if="chosen">
            <line v-for="({ point },i) in sources" :key="'s'+i" :x1="x(point)" :y1="y(point)" :x2="x(chosen)" :y2="y(chosen)"
                  class="stroke-cyan-300" stroke-width="1.7" marker-end="url(#origin)"/>
            <line v-for="({ point },i) in uses" :key="'d'+i" :x2="x(point)" :y2="y(point)" :x1="x(chosen)" :y1="y(chosen)"
                  class="stroke-purple-300" stroke-width="1.7" marker-end="url(#destination)"/>
          </template>
          <circle v-for="point in plotted" :key="point.hitId" role="button" tabindex="0"
                  :aria-pressed="point === chosen" :data-hit="point.hitId"
                  :class="point === chosen ? 'fill-yellow-400' : linked.get(point.hitId)"
                  :fill="color(point)" :cx="x(point)" :cy="y(point)" :r="point === chosen ? 6 : 4"
                  @click="pick(point)" @keydown.enter="pick(point)" @keydown.space.prevent="pick(point)">
            <title>{{ time(point.tsNs) }} · {{ skill(point) }} · {{ point.damage }}</title>
          </circle>
        </svg>
      </div>
    </section>
    <section class="proof">
      <div class="heading">
        <h2>{{ t.hitDetail }}</h2>
        <button :aria-label="t.prevHit" :disabled="index <= 0" @click="pick(visible[index-1])">‹</button>
        <span>{{ chosen ? time(chosen.tsNs) : '—' }}</span>
        <button :aria-label="t.nextHit" :disabled="index < 0 || index >= visible.length-1" @click="pick(visible[index+1])">›</button>
        <b class="ml-auto text-yellow-400">{{ chosen?.damage ?? '—' }}</b>
      </div>
      <div v-if="chosen" ref="evidence" tabindex="0" class="evidence">
        <div class="hero">
          <strong :style="{color:color(chosen)}">{{ skill(chosen) }}</strong>
          {{ chosen.playerInstanceId ? store.aliases(chosen.playerInstanceId).name : t.unknown }}
          <small v-if="chosen.playerInstanceId && detail?.current.attackerInstanceId && chosen.playerInstanceId !== detail.current.attackerInstanceId">{{ t.ownerCredit }}</small>
          <span v-if="flags" class="text-yellow-400">{{ flags }}</span>
          <small>{{ t.hit }} #{{ chosen.hitId }}  · {{ t.attacker }} #{{ detail?.current.attackerInstanceId ?? "?" }} → {{ t.defender }} {{ detail?.current.targetInstanceId ? '#' + detail.current.targetInstanceId : t.unknown }}</small>
        </div>
        <div class="grid-detail">
          <div class="breakdown">
            <h3>{{ t.breakdown }}</h3>
            <template v-if="detail?.observation">
              <div class="line">{{ t.spawnAttack }}<b>{{ detail.observation.attack ?? "—" }}</b></div>
              <div class="line">{{ t.damageAttack }}<b>{{ detail.observation.damageAttack ?? "—" }}</b></div>
              <div class="line">{{ t.targetDefence }}<b>{{ detail.observation.defence ?? "—" }}</b></div>
              <div class="line">{{ t.floating }} ÷ {{ t.spawnAttack }}<b>{{ detail.observation.ratio?.toFixed(4) ?? "—" }}</b></div>
              <small>{{ t.ratioHint }}</small>
              <h3>{{ t.beforeHit }} · {{ detail.observation.active.length }}</h3>
              <small v-if="!detail.observation.active.length">{{ t.noEffects }}</small>
              <div v-for="(layer,i) in detail.observation.active" :key="i">
                <div class="line">{{ layer.side === "attack" ? t.attacker : t.defender }} {{ layer.effect == null ? '#?' : effectName(layer.effect) }}
                  <b>{{ layer.previous != null ? layer.previous + " → " : "" }}{{ layer.count ?? "?" }} {{ t.stacks }}</b>
                </div>
                <small>{{ t.caster }} #{{ layer.caster ?? "?" }} · {{ t.updatedAgo(layer.elapsedMs) }}</small>
              </div>
              <small v-if="detail.observation.active.length">{{ t.effectsHint }}</small>
            </template>
            <div v-if="detail?.baseDamage" class="line">{{ t.base }}<b>{{ detail.baseDamage }}</b></div>
            <div v-for="(mod,i) in detail?.modifiers" :key="i" class="line">{{ mod.name }}<b>{{ mod.damage }}</b></div>
            <div v-if="detail?.current.shieldAbsorbed" class="line">{{ t.shield }}<b>{{ detail.current.shieldAbsorbed }}</b></div>
            <div class="line">{{ t.amount }} {{ detail?.current.estimated ? t.estimated : '' }}<b>{{ chosen.damage }}</b></div>
            <div v-if="!detail" class="line">{{ store.detailFailed ? t.queryFailed : t.loading }}</div>
          </div>
          <div v-if="sources.length || uses.length" class="flows">
            <template v-for="(group,index) in [sources,uses]" :key="index">
              <h3 v-if="group.length" :class="index ? 'text-purple-300' : 'text-cyan-300'">{{ index ? t.destinations : t.origins }}</h3>
              <button v-for="({point,name,count},i) in group" :key="i" class="line"
                      :data-origin="index ? undefined : point.hitId" :data-destination="index ? point.hitId : undefined"
                      @click="pick(point)">
                <span :class="index ? 'text-purple-300' : 'text-cyan-300'">{{ time(point.tsNs) }}</span>
                {{ skill(point) }} <b>{{ name }} × {{ count }} ↗</b>
              </button>
            </template>
          </div>
          <div v-if="detail?.revisions.length" class="history">
            <h3>{{ t.revisions }}</h3>
            <div v-for="row in detail.revisions" :key="row.revision" class="line">
              #{{ row.revision }} · {{ time(row.tsNs) }} <b>{{ row.countable ? row.damage ?? '—' : t.withdrawn }}</b>
            </div>
          </div>
        </div>
      </div>
      <div v-else class="m-auto">{{ t.noDamage }}</div>
    </section>
  </div>
</template>

<style scoped>
.single { display:grid; grid-template-columns:minmax(0,1fr) clamp(365px,33vw,555px); flex:1; min-height:0; gap:var(--gap); font-size:var(--small) }
section { display:flex; flex-direction:column; min-height:0; min-width:0; background:var(--colors-stone-900); border:1px solid var(--colors-stone-700); border-radius:7px; overflow:hidden }
.heading,.hero,.line { display:flex; align-items:center; gap:8px; padding:2px var(--pad); border-bottom:1px solid var(--colors-stone-700); overflow-wrap:anywhere }
.heading { height:clamp(29px,2.45em,38px); flex:none; white-space:nowrap }
h2,h3 { font-weight:600 }
.heading button,select { color:var(--colors-yellow-400); background:var(--colors-stone-800); padding-inline:5px; border-radius:3px }
.proof .heading button { font-size:1.35em }
.heading b { font-size:1.2em }
.hero { padding-block:6px; flex-wrap:wrap }
.hero small { color:var(--colors-stone-400) }
.scatter { margin:14px 15px 25px 55px; flex:1; min-height:0; position:relative }
svg { overflow:visible; position:absolute; inset:0; color:var(--colors-stone-400) }
text { fill:currentColor; font-size:11px }
circle { cursor:pointer }
circle:focus-visible, circle[aria-pressed=true] { stroke:white; stroke-width:1.5px }
.origin { fill:var(--colors-cyan-300) }
.destination { fill:var(--colors-purple-300) }
.proof { container-type:inline-size }
.evidence { overflow:auto; scrollbar-width:thin; min-height:0 }
.line { width:100%; min-height:clamp(25px,1.95em,30px) }
.line b { margin-left:auto }
h3 { background:var(--colors-stone-800); padding:2px var(--pad); min-height:23px }
@media(max-width:1050px) and (min-height:541px) {
  .single { grid-template-columns:minmax(0,1fr); grid-template-rows:minmax(0,1fr) auto }
  .proof { max-height:min(48dvh,380px) }
  @container (min-width:640px) {
    .grid-detail:has(.flows) { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)) }
    .flows { grid-column:2; grid-row:1/3; border-left:1px solid var(--colors-stone-700) }
  }
}
@media(max-width:730px) { .proof { max-height:min(48dvh,335px) } .line { min-height:23px } .heading { gap:4px } }
@media(max-height:540px) { .single { grid-template-columns:minmax(0,1.1fr) minmax(0,1fr) } .proof { max-height:none } .line { min-height:21px } }
</style>
