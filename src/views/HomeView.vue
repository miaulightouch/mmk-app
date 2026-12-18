<script setup lang="ts">
import {remote} from '../remote'
import { computed, onMounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import RecordingLanguage from '../settings/RecordingLanguage.vue'
import CombatShell from '../combat/CombatShell.vue'
import AnalysisView from './AnalysisView.vue'
import CombatPanels from '../combat/CombatPanels.vue'
import Timeline from '../combat/Timeline.vue'
import { clock, formatSummary, strings } from '../combat/i18n'
import { CaptureState, VersionState } from '../proto/gen/mmk_pb'
import { useCombatStore } from '../stores/combat'
import { useCoreStore } from '../stores/core'

const props = defineProps<{ analysis?: boolean }>()
const combat = useCombatStore()
const replay = ref(false), path = ref(''), root = ref('')
const hitTab = ref(false)
const personal = computed(() => !props.analysis && combat.personal)
const core = useCoreStore()
watch(() => core.mode, mode => {
  if (mode === 'recording') replay.value = true
}, { immediate: true })
const timeline = ref<InstanceType<typeof Timeline>>()
const text = computed(() => strings[combat.locale])
const labels = computed(() => [
  personal.value ? text.value.myDps : text.value.allDps, text.value.damage,
  text.value.critical, text.value.combo, text.value.pursuit, text.value.duration,
])
const duration = computed(() => {
  if (!combat.page?.firstTsNs) return '—'
  const range = combat.page.range
  return clock(range ? BigInt(range.endNs) - BigInt(range.startNs) : combat.last - combat.first)
})
const reports = computed(() => {
  const protocol = core.version?.state === VersionState.PROTOCOL_DISABLED
  const scope = protocol || core.version?.disabledModels.length
    ? core.version?.sourceGeneration : core.disabledModelSource
  return [
    !remote && core.state?.kind === 'NotFound' && text.value.notFound,
    combat.page?.synthetic && text.value.synthetic,
    combat.encounter?.end?.reason === 'recordingEof' && text.value.recordingEof,
    combat.source?.completeness === 'incomplete' && text.value.incomplete,
    combat.failed && text.value.queryFailed,
    (core.captureError || core.resendError || core.status?.state === CaptureState.ERROR) && text.value.commandFailed,
    core.status?.state === CaptureState.NO_NPCAP && text.value.npcap,
    (protocol || core.modelDisabled) && (scope ? text.value.source + ' ' + scope : text.value.process)
      + ' · ' + (protocol ? text.value.protocol : text.value.disabled),
  ].filter(Boolean).join(' · ')
})
const casts = computed(() => {
  const page = combat.page
  if (!page) return null
  if (!personal.value) return page.casts
  if (page.trend.some(bin => bin.casts > 0 && bin.localCasts === null)) return null
  return page.trend.reduce((sum, bin) => sum + (bin.localCasts ?? 0), 0)
})
const noSelf = computed(() => personal.value && !combat.page?.trend.some(bin => bin.localCasts !== null))
const showCasts = computed(() => personal.value || !!casts.value)
const interval = computed(() => {
  const [first, next] = combat.page?.trend ?? []
  if (!first || !next) return ''
  const ns = BigInt(next.tsNs) - BigInt(first.tsNs)
  const seconds = Number(ns) / 1e9
  return ' / ' + (seconds < .001 ? '<0.001' : Number(seconds.toFixed(3))) + ' ' + text.value.seconds
})
const empty = computed(() => {
  if (combat.failed) return text.value.queryFailed
  if (!combat.page) return combat.loading ? text.value.loading : text.value.noSource
  return noSelf.value ? text.value.noSelf : text.value.noEvents
})
const chartReady = computed(() => !!combat.page?.firstTsNs && !noSelf.value)

onMounted(() => void combat.refresh())
</script>

<template>
  <CombatShell :analysis="analysis">
    <template #header>
      <button v-if="!analysis" class="scope" data-testid="scope" :class="combat.personal ? 'bg-yellow-400 text-stone-950' : 'bg-stone-800 text-yellow-400'"
              :aria-pressed="combat.personal" :title="combat.personal ? text.everyone : text.personal"
              @click="combat.personal = !combat.personal">
        {{ combat.personal ? text.personal : text.everyone }}
      </button>
      <div v-else class="tabs" role="tablist" @keydown.left.prevent="hitTab = false" @keydown.right.prevent="hitTab = true">
        <button id="tab-dps" role="tab" :aria-selected="!hitTab" aria-controls="dps" @click="hitTab = false">
          <svg viewBox="0 0 20 20"><path d="M1 12h4l3-8 4 13 3-9 2 4h2"/></svg>{{ text.dpsTab }}
        </button>
        <button id="tab-hit" role="tab" :aria-selected="hitTab" aria-controls="single" @click="hitTab = true">
          <svg viewBox="0 0 20 20"><circle cx="4" cy="13" r="2"/><circle cx="11" cy="5" r="2"/><circle cx="16" cy="12" r="2"/><path d="m5 11 5-4m2 0 3 3"/></svg>{{ text.hitTab }}
        </button>
      </div>
    </template>
    <div v-if="!remote" class="sourcebar">
      <strong>{{ text.observation }} · {{ combat.live?.accountConfirmed ? text.verified : text.sessionOnly }}</strong>
      <select :disabled="!core.mode" v-model="core.region" :aria-label="text.server"><option>TW</option><option>JP</option></select>
      <RecordingLanguage v-if="core.mode === 'recording'" />
      <button :disabled="!core.liveMode" @click="core.startLive()">{{ text.startLive }}</button>
      <button @click="core.stop()">{{ text.stop }}</button>
      <button @click="replay = !replay">{{ text.recordingFile }} {{ replay ? '▴' : '▾' }}</button>
      <span>{{ core.status?.state === CaptureState.ERROR ? text.sourceError : core.captureEnded ? text.ended : core.state && text.states[core.state.kind] }} · {{ text.processEvents }} {{ core.factsReceived }}</span>
    </div>
    <div v-else-if="combat.encounter" class="sourcebar"><strong>{{ text.observation }} · {{ combat.saved ? text.saved : combat.live?.accountConfirmed ? text.verified : text.sessionOnly }}</strong></div>
    <form v-if="replay" class="sourcebar" @submit.prevent="core.startRecording(path.trim(), 'FAST', root.trim())">
      <input required v-model="path" :placeholder="text.fileHint" :aria-label="text.filePath"/>
      <input v-model="root" :placeholder="text.clientHint" :aria-label="text.clientFolder"/>
      <button :disabled="!core.mode">{{ text.play }}</button>
    </form>
    <div v-if="reports" class="report bg-amber-950 text-amber-300" role="status">
      {{ reports }} <RouterLink v-if="!remote" to="/diagnostics">{{ text.diagnostics }} →</RouterLink>
    </div>
    <AnalysisView v-if="analysis" :key="combat.sessionKey" v-model:hit-tab="hitTab"/>
    <CombatPanels v-else-if="combat.encounter" :key="combat.sessionKey" :data="combat.encounter" :personal="personal"/>
    <template v-if="!combat.encounter && !(analysis && hitTab)">
      <section class="panel cards">
        <div v-for="(label, index) in labels" :key="label">
          <b class="text-stone-400">{{ label }}</b><strong>{{ index === 5 ? duration : formatSummary(null) }}</strong>
        </div>
      </section>
      <div class="comparison" :class="{ personal, analysis }">
        <section class="panel chart">
          <div class="title">
            <h2>{{ chartReady ? (showCasts ? text.casts : text.events) + interval : text.status }}</h2>
            <span v-if="combat.page && !noSelf" data-testid="casts" class="text-stone-400">
              · {{ showCasts ? (casts ?? '—') : text.casts + ' ' + casts }}
            </span>
            <div v-if="combat.page?.firstTsNs" class="tools">
              <button v-if="combat.position !== null || timeline?.plot.following === false"
                      @click="timeline ? timeline.latest() : combat.latest()">{{ text.latest }}</button>
              <button :aria-pressed="!combat.selection && !combat.recent" @click="combat.select(null)">{{ text.all }}</button>
              <button :aria-pressed="combat.recent" @click="combat.lastThirty()">{{ text.recent }}</button>
              <button class="text-yellow-400" :disabled="!combat.selection && !combat.recent"
                      @click="combat.select(null)">{{ text.reset }}</button>
            </div>
          </div>
          <Timeline v-if="chartReady && combat.page" ref="timeline" :key="combat.sessionKey"
                    :first="combat.first" :head="combat.head" :trend="combat.page.trend"
                    :personal="personal" :casts="showCasts" :locale="combat.locale"
                    :selection="combat.selection || combat.recent ? combat.page.range : null"
                    @select="combat.select" @latest="combat.latest"/>
          <div v-else class="empty">{{ empty }}</div>
        </section>
        <section v-if="!personal" class="panel ranking" data-testid="ranking">
          <h2>{{ text.ranking }}</h2>
          <div class="empty">
            <svg class="text-amber-300" width="30" height="30" viewBox="0 0 24 24" fill="none" stroke="currentColor">
              <path d="M2 12h5l3-8 4 16 3-8h5"/>
            </svg>
            <strong class="text-stone-100">{{ text.noDamage }}</strong>
            <p>{{ combat.page?.hasHits ? text.unverified : text.noAttribution }}</p>
          </div>
        </section>
      </div>
      <section v-if="!analysis" class="panel skills">
        <h2>{{ text.skills }} <RouterLink to="/analysis" class="float-right text-yellow-400">{{ text.analysis }} →</RouterLink></h2>
        <div class="empty"><strong class="text-stone-100">{{ text.noSkills }}</strong></div>
      </section>
    </template>
  </CombatShell>
</template>

<style scoped>
.scope { width: 4.4em; padding: 4px; border-radius: 5px; font-weight: 600; flex: none }
.report { padding: 5px var(--pad); display: flex; flex-wrap: wrap; justify-content: space-between; border-radius: 6px }
.panel { min-width: 0; background: var(--colors-stone-900); border: 1px solid var(--colors-stone-700); border-radius: 8px; padding: var(--pad); display: flex; flex-direction: column; gap: var(--gap); flex: none }
h2 { font-size: 1.1em; font-weight: 700 }
.cards { display: grid; grid-template-columns: repeat(3,minmax(0,1fr)); column-gap: 0; padding-inline: 0 }
.cards div { min-width: 0; display: flex; align-items: center; justify-content: space-between; gap: 3px; padding-inline: var(--pad); font-size: var(--small) }
.cards div:not(:nth-child(3n+1)) { border-left: 1px solid var(--colors-stone-700) }
.cards b { font-weight: 700; color: var(--colors-stone-100); overflow-wrap: anywhere }
.cards strong { font-size: 1.3em; font-weight: 600 }
.cards div:first-child strong { color: var(--colors-yellow-400) }
.comparison { flex: 1 0 auto; min-width: 0; display: grid; gap: var(--gap); grid-template-rows: minmax(185px,1fr) auto }
.title, .tools { display: flex; gap: 4px; align-items: center; flex-wrap: wrap }
.title span, .tools { font-size: var(--small) }
.tools { margin-left: auto; gap: 2px }
.tools button { padding: 4px; border-radius: 4px }
.tools button[aria-pressed=true] { background: var(--colors-yellow-900); color: var(--colors-yellow-200) }
.empty { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; gap: 5px; color: var(--colors-stone-400); padding: var(--pad); min-height: 76px }
.ranking .empty { min-height: clamp(130px, 24vh, 200px); max-width: 340px; align-self: center }
.skills .empty { min-height: clamp(76px, 13vh, 110px) }
.analysis .ranking .empty { min-height: clamp(100px, 17vh, 170px) }
.empty p { font-size: var(--small); text-wrap: balance }
.skills h2 a { font-size: var(--small); font-weight: 500 }
.skills h2 { position: sticky; top: 0; background: var(--colors-stone-900) }
.comparison.personal { grid-template-rows: minmax(185px,1fr) }
@media (min-width: 640px) and (orientation: landscape) {
  .comparison:not(.personal) { grid-template-columns: minmax(0,1.15fr) minmax(0,1fr); grid-template-rows: minmax(185px,1fr) }
}
@media (min-width: 768px) and (min-height: 600px) {
  .cards div { font-size: .95em }
  .cards strong { font-size: 1.45em }
  .tools button { padding: 4px 7px }
}
@media (min-width: 1152px), (min-width: 720px) and (max-height: 540px) {
  .cards { grid-template-columns: repeat(6,minmax(0,1fr)) }
  .cards div:nth-child(4) { border-left: 1px solid var(--colors-stone-700) }
}
@media (max-width: 374px) {
  .cards div { padding-inline: 3px; font-size: 10px }
}
.report { font-size:var(--small); max-height:3.5em; overflow:auto; flex:none; padding-block:2px }
.tabs { display:flex; height:100%; flex:none }
.tabs button { display:flex; align-items:center; justify-content:center; gap:.4em; padding-inline:1em; font-weight:600; color:var(--colors-stone-400) }
.tabs svg { width:17px; stroke:currentColor; stroke-width:1.6; fill:none }
.tabs [aria-selected=true] { color:var(--colors-yellow-400); background:color-mix(in srgb,currentColor 10%,transparent); box-shadow:inset 0 -2px }
@media(max-width:730px) and (min-height:541px) {
  .tabs { width:100%;height:28px }
  .tabs button { flex:1 }
}
.analysis.comparison { min-height:0; flex:1; grid-template-rows:minmax(0,1fr) minmax(0,.65fr) }
.analysis.comparison .panel { min-height:0; overflow:auto }
.analysis.comparison :deep(.plot), .analysis.comparison .empty { min-height:0 }
@media(orientation: landscape) and (min-width:640px) {
  .analysis.comparison { grid-template-rows:minmax(0,1fr) }
}
</style>

<style scoped>
.sourcebar{display:flex;flex-wrap:wrap;align-items:center;gap:8px;padding:6px 10px;background:#251f19;border:1px solid #493b26;border-radius:7px}
.sourcebar strong{color:#facc15;margin-right:auto}
.sourcebar input,.sourcebar select,.sourcebar button{padding:4px 9px;background:#181512;color:#fff1c7;border-radius:5px;border:1px solid #62533a}
.sourcebar input{flex:1;min-width:145px}
.sourcebar span{font-size:12px;color:#c4b8a3}
@media (max-width: 1100px) {
  .sourcebar:has(#language) { gap:4px; padding:3px 5px; font-size:var(--small) }
  .sourcebar:has(#language) :is(select, button) { padding-inline:5px }
}
</style>
