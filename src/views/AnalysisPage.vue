<script setup lang="ts">
// Fight analysis, for one player or our whole side, a tab at a time under whom it is of: who did how much (the
// list picks whom the rest shows, and whom the chart compares), six numbers and DPS over the fight (drag to pick a
// span; everything else follows it), how much each skill did, each hit and why, and when each skill was used. A
// name picked on the list tab shows the DPS, or goes back to the tab the header's name opened it from; a skill
// picked, its hits. Wide, the list stays on the left and a name picked keeps the tab. Numbers: lib/analysis.ts.
import { useIntervalFn, useResizeObserver } from '@vueuse/core'
import { useNarrow } from '@/lib/media'
import { useTabSwipe } from '@/lib/tabSwipe'
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from 'reka-ui'
import { computed, onBeforeUnmount, ref, shallowRef, useTemplateRef, watch } from 'vue'
import { useRouter } from 'vue-router'
import RosterTable from '@/components/analysis/RosterTable.vue'
import HitCauses from '@/components/analysis/HitCauses.vue'
import Rotation from '@/components/analysis/Rotation.vue'
import SkillBars from '@/components/analysis/SkillBars.vue'
import StatTiles from '@/components/analysis/StatTiles.vue'
import PersonalOnlyNote from '@/components/PersonalOnlyNote.vue'
import TrendChart from '@/components/analysis/TrendChart.vue'
import { TEAM_LINES, buildFight, folded, sideText, rotation, skillRows, spanOf, spanSecs, stats, type Span } from '@/lib/analysis'
import { api } from '@/lib/backend'
import type { TimeView, ValueView } from '@/lib/chart/view'
import { detailActors, detailFrom, joinDetail } from '@/lib/detail'
import { actorColors } from '@/lib/colors'
import { dur, fmt } from '@/lib/format'
import { useEscape } from '@/lib/nav'
import { theme } from '@/lib/theme'
import { useMeterStore } from '@/stores/meter'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import type { HitLog, Msg, TimelineDetail } from '@/types'
import { host, N, own, t, type Key } from '@/lib/i18n'

const meter = useMeterStore()
const names = useNamesStore()
const prefs = usePrefsStore()
const router = useRouter()
useEscape(() => router.push({ name: 'meter' }))

const detail = shallowRef<TimelineDetail | null>(null)
/** Hits of the view the detail was loaded for, to reload a live fight only when it changed. */
let loadedHits = -1
/** The fight the detail is of. */
let loadedId: number | null = null
let loading = false
/** Fetch the detail of the fight in view; with `more`, only what the live fight added since (lib/detail.ts),
 * and the whole of it again when that does not join onto what was fetched before. */
async function load(more = false) {
  const v = meter.view
  if (!v) {
    detail.value = null
    loadedId = null
    return
  }
  if (loading) return
  loading = true
  try {
    let d: TimelineDetail | null
    const r = meter.replay
    if (r?.id === v.id) {
      // A fight played again: as it stood at the time shown.
      d = await api.replayDetail(v.id, r.at)
    } else {
      const old = more && loadedId === v.id ? detail.value : null
      const from = detailFrom(old)
      d = await api.fightDetail(v.id, from, detailActors(old))
      if (d && from !== undefined) d = joinDetail(old, d) ?? (await api.fightDetail(v.id))
    }
    if (meter.view?.id === v.id) {
      detail.value = d
      loadedId = v.id
      loadedHits = v.hits
    }
  } finally {
    loading = false
  }
}
watch(() => [meter.view?.id, meter.view?.step], () => load(), { immediate: true })
// A live fight, or one played again, is reloaded about once a second while it changes.
useIntervalFn(() => {
  const v = meter.view
  if (v && (meter.viewingId === null || meter.replay) && v.hits !== loadedHits) void load(true)
}, 1000)

const fight = computed(() => {
  const d = detail.value
  const v = meter.view
  if (!d || !v || !d.actors.length) return null
  // Pets too, also when the meter leaves them out: the list counts them in their owners, or on their own. And
  // those past the most the view sends, from the detail.
  const inView = new Set(v.actors.map((a) => a.id))
  const all = [...v.actors, ...d.actors.flatMap((a) => (a.actor && !inView.has(a.id) ? [a.actor] : []))]
  const colors = actorColors(all, meter.isSelf, theme())
  return buildFight(d, v, all, {
    actorName: names.actorName,
    colorOf: (a) => colors.get(a.id) ?? theme().other,
    skillName: names.skillName,
    isSelf: meter.isSelf,
    jobName: names.jobName,
    other: theme().other,
  })
})
/** Pets counted in their owners (設定 › 顯示). */
const fold = computed(() => prefs.foldPets)
/** The actors as listed: with their pets when folded. */
const list = computed(() => (fight.value ? folded(fight.value, fold.value) : []))
const find = (id: number | null) => (id === null ? null : (list.value.find((w) => w.id === id) ?? fight.value?.actors.find((w) => w.id === id) ?? null))

/** One player's id, or null for our whole side. Starts at the player picked on the meter, else our own. */
const whoId = ref<number | null>(meter.selected)
let picked = meter.selected !== null
const who = computed(() => find(whoId.value))
/** Players ticked to compare on the DPS chart. */
const compareIds = ref<number[]>([])
watch(() => meter.view?.id, () => (compareIds.value = []))
const compare = computed(() => compareIds.value.map(find).filter((w) => w !== null))
// Until the fight is known, and when the player left the list (pets hidden, another fight): our own
// character, else everyone.
watch(
  fight,
  (f) => {
    if (!f || (picked && (whoId.value === null || f.actors.some((w) => w.id === whoId.value)))) return
    whoId.value = f.actors.find((w) => w.self)?.id ?? null
    picked = true
  },
  { immediate: true },
)

/** Seconds picked on the DPS chart; null for the whole fight. */
const range = ref<[number, number] | null>(null)
watch(() => meter.view?.id, () => (range.value = null))
const span = computed<Span>(() => {
  const f = fight.value
  if (!f) return [0, 0]
  return range.value ? spanOf(f, range.value[0], range.value[1]) : [0, f.n]
})
const whole = computed(() => !range.value)
/** Seconds the time charts show (zoomed into), or null for all; one for them all. */
const view = ref<TimeView | null>(null)
/** Values the DPS chart and the hits show (zoomed into), each its own, or null for their scale. */
const trendY = ref<ValueView | null>(null)
const hitsY = ref<ValueView | null>(null)
watch(() => meter.view?.id, () => (view.value = trendY.value = hitsY.value = null))
/** Back to all of the fight and the values' own scale. */
function unzoom() {
  view.value = trendY.value = hitsY.value = null
}

// A player's place among those listed (with their pets when folded); a pet's among everyone.
const numbers = computed(() => fight.value && stats(fight.value, who.value, span.value, whole.value, who.value && !list.value.includes(who.value) ? fight.value.actors : list.value))
const whoNote = computed(() => {
  const w = who.value
  if (!w) return ''
  const owner = w.owner !== null ? fight.value?.actors.find((o) => o.id === w.owner)?.name : undefined
  return [w.job, owner ? t('analysis.ownerSummon', { name: owner }) : '', w.parts ? t('analysis.inclSummons', { n: w.parts.length - 1 }) : ''].filter(Boolean).join(t('common.sep'))
})
const side = computed(() => (fight.value ? sideText(fight.value) : ''))
const skills = computed(() => (fight.value && who.value ? skillRows(fight.value, who.value, span.value, whole.value) : []))
/** Hits one by one of the player in view (with their pets), from the fight's record (saved fights only: the
 * backend says so for others). */
const hitLog = shallowRef<HitLog | null>(null)
const hitNote = ref<Msg | ''>('')
let hitsFor = ''
watch(
  () => [meter.view?.id, who.value?.id, (who.value?.parts ?? []).length] as const,
  async () => {
    const v = meter.view,
      w = who.value
    const key = v && w ? `${v.id}:${(w.parts ?? [w]).map((p) => p.id).join(',')}` : ''
    if (key === hitsFor) return
    hitsFor = key
    hitLog.value = null
    hitNote.value = ''
    if (!v || !w) return
    hitNote.value = own('common.loading')
    try {
      const log = await api.fightHits(v.id, (w.parts ?? [w]).map((p) => p.id))
      if (hitsFor !== key) return
      hitLog.value = log
      hitNote.value = log.hits.length ? '' : own('analysis.noHitData')
    } catch (e) {
      // What the backend said (the app's call and a web page's both throw it).
      if (hitsFor === key) hitNote.value = e instanceof Error ? e.message : (e as Msg)
    }
  },
  { immediate: true },
)
/** Anyone in the fight by id: those on our side, and the targets they hit. */
const nameOf = computed(() => {
  const m = new Map<number, string>()
  for (const a of meter.view?.actors ?? []) {
    m.set(a.id, names.actorName(a))
    for (const [id, , kind] of a.targets) if (!m.has(id)) m.set(id, names.targetName(id, kind))
  }
  return (id: number) => m.get(id) ?? names.targetName(id, null)
})
const lanes = computed(() => (who.value ? rotation(who.value) : []))
/** What the fight's lists and marks leave out (meter/src/view.rs, fight.rs), said where they are shown. */
const leftOut = computed(() => ({
  actors: detail.value?.actorsLeftOut ?? 0,
  breaks: meter.view?.breaksLeftOut ?? 0,
  // The timeline draws the uses of the one picked (not its pets': `folded` keeps its own `uses`).
  casts: who.value?.actor.castsLeftOut ?? 0,
}))
// Tabs. Wide (as the @4xl container query), the list is beside them and has none of its own.
const page = useTemplateRef<HTMLElement>('page')
// Taken a frame later, out of the observer's callback: the layout it changes (the list beside or in a tab, and the
// page's scroll bar with it) would otherwise hold back other observers' notes in the same frame.
const wide = ref(false)
let wideFrame = 0
useResizeObserver(page, ([e]) => {
  const w = e!.contentRect.width
  cancelAnimationFrame(wideFrame)
  wideFrame = requestAnimationFrame(() => (wide.value = w >= 896))
})
onBeforeUnmount(() => cancelAnimationFrame(wideFrame))
const narrow = useNarrow()
type Tab = 'roster' | 'trend' | 'skills' | 'hits' | 'rotation'
const tab = ref<Tab>('roster')
watch(wide, (w) => w && tab.value === 'roster' && (tab.value = 'trend'), { immediate: true })
const TABS = computed(() =>
  ([['roster', N('analysis.roster')], ['trend', N('analysis.trend')], ['skills', N('common.skill')], ['hits', N('analysis.hitsTab')], ['rotation', N('analysis.timeline')]] as [Tab, Key][]).filter(([key]) => !(wide.value && key === 'roster')),
)
// On a phone: swipe sideways over the page to the next tab.
const pane = ref<HTMLElement | null>(null)
useTabSwipe(page, () => TABS.value.map(([key]) => key), tab, narrow, pane)
/** The tab the header's name opened the list from (phone): a name picked there goes back to it. */
const back = ref<Tab | null>(null)
function openRoster() {
  back.value = tab.value === 'roster' ? null : tab.value
  tab.value = 'roster'
}
function onPick() {
  tab.value = back.value ?? 'trend'
  back.value = null
}
/** Tabs that are of one player: with our whole side shown, they ask for one. */
const ONE: Tab[] = ['skills', 'hits', 'rotation']
/** A skill picked on the skills tab: the hits tab shows its hits. */
const hitSkill = ref<{ name: string; ids: number[] } | null>(null)
watch(() => who.value?.id, () => (hitSkill.value = null))
function pickSkill(r: { name: string; ids: number[] }) {
  hitSkill.value = { name: r.name, ids: r.ids }
  tab.value = 'hits'
}

const smoothSecs = computed(() => Math.max(3, prefs.smoothSecs))
const rangeText = computed(() => range.value && `${dur(range.value[0])}–${dur(range.value[1])}`)
const empty = computed(() => (!meter.view?.hits ? t('common.noFights') : detail.value && !fight.value ? t('analysis.noSkillData') : t('common.loading')))
</script>

<template>
  <!-- Whom it is of and the tabs on top; under them a tab at a time (the six numbers on the trend's). Wide: the list on the left two fifths and the tabs on the
       right, each scrolling on its own. -->
  <main ref="page" class="page @container" min-h-0 overflow-auto p-2>
    <p v-if="!fight" class="empty" h-full grid place-items-center>{{ empty }}</p>
    <div v-else flex flex-col gap-1.5 class="@4xl:(grid grid-cols-5 h-full)">
      <section v-if="wide" class="card" col-span-2 min-h-0 overflow-auto flex flex-col>
        <div class="card-head">
          <h2 class="card-title">{{ t('analysis.whoDidHowMuch') }}</h2>
          <span class="hint" truncate>{{ t('analysis.rosterHint') }}</span>
        </div>
        <RosterTable v-model:focus="whoId" v-model:compare="compareIds" :fight="fight" :list="list" :side="side" :span="span" :secs="spanSecs(fight, span)" />
        <p v-if="leftOut.actors" class="hint" px-2 py-1 data-left-out>{{ t('analysis.actorsLeftOut', { n: fmt(leftOut.actors) }) }}</p>
      </section>

      <!-- Its parts keep their height (shrink-0) and the column scrolls: a long tab would otherwise squeeze the tabs away. -->
      <TabsRoot v-model="tab" flex flex-col gap-1.5 min-w-0 class="@4xl:(col-span-3 min-h-0 overflow-auto) [&>*]:shrink-0">
        <section class="card" flex flex-col gap-1 p-1.5 sticky top-0 z-10>
          <h2 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 px-1 min-w-0 text-sm>
            <i v-if="who" shrink-0 size-2.5 rounded-full :style="{ background: who.color }"></i>
            <!-- On a phone the name opens the list, and a name picked there brings you back. -->
            <button v-if="!wide" type="button" flex items-center gap-0.5 min-w-0 cursor-pointer :title="t('analysis.changePlayer')" data-change-player @click="openRoster">
              <b font-semibold text-strong truncate>{{ who ? who.name : t('analysis.team') }}</b><span shrink-0 text-muted text-xs>▾</span>
            </button>
            <b v-else font-semibold text-strong truncate :title="who?.name">{{ who ? who.name : t('analysis.team') }}</b>
            <!-- The note after the name, or on a line of its own where it doesn't fit beside it; cut only where a line can't hold it. -->
            <span class="hint" grow max-w-full truncate>{{ who ? whoNote : side }}</span>
            <span class="hint" whitespace-nowrap>{{ rangeText ?? t('analysis.wholeFight') }}</span>
            <button v-if="who" type="button" class="btn" shrink-0 py-0.5 text-xs whitespace-nowrap @click="whoId = null">{{ t('analysis.clearTeam') }}</button>
          </h2>
          <PersonalOnlyNote v-if="meter.view?.personalOnly" />
          <TabsList :aria-label="t('analysis.analysis')" class="tab-bar -mx-1.5 -mb-1.5 mt-0.5 border-b-0 border-t rounded-b-xl">
            <TabsTrigger
              v-for="[key, label] in TABS"
              :key="key"
              :value="key"
              class="tab-item"
            >
              {{ t(label) }}
            </TabsTrigger>
          </TabsList>
        </section>

        <div ref="pane" flex flex-col gap-1.5 min-w-0>
          <TabsContent v-if="!wide" value="roster" class="card" flex flex-col>
            <!-- A phone held sideways has room for few rows: the tab names the list already. -->
            <div class="card-head" short:hidden>
              <h2 class="card-title">{{ t('analysis.whoDidHowMuch') }}</h2>
              <span class="hint" truncate>{{ t('analysis.rosterHint') }}</span>
            </div>
            <RosterTable v-model:focus="whoId" v-model:compare="compareIds" :fight="fight" :list="list" :side="side" :span="span" :secs="spanSecs(fight, span)" @pick="onPick" />
            <p v-if="leftOut.actors" class="hint" px-2 py-1 data-left-out>{{ t('analysis.actorsLeftOut', { n: fmt(leftOut.actors) }) }}</p>
          </TabsContent>

          <TabsContent value="trend" flex flex-col gap-1.5>
            <StatTiles v-if="numbers" :stats="numbers" :one="!!who" :color="who?.color ?? ''" :team="side" />
            <section class="card" flex flex-col>
              <div class="card-head" justify-start>
                <h2 class="card-title">{{ t('analysis.dpsTrend') }}</h2>
                <span class="hint max-sm:hidden">{{ t('analysis.secondsAverage', { n: smoothSecs }) }}</span>
                <!-- The legend gives way to the span's button on a phone, so the row stays one line. -->
                <span flex items-center gap-1 whitespace-nowrap class="hint" :class="{ 'max-sm:hidden': range }"><i size-2.5 rounded-xs bg-bad opacity-40></i>{{ who ? t('analysis.idle') : t('analysis.teamIdle') }}</span>
                <span v-if="compare.length" class="hint" whitespace-nowrap :class="{ 'max-sm:hidden': range }">{{ t('analysis.comparing', { n: compare.length }) }}</span>
                <span v-else-if="!who && fight.actors.length > TEAM_LINES" class="hint max-sm:hidden" whitespace-nowrap>{{ t('analysis.top', { n: TEAM_LINES }) }}</span>
                <span v-if="(who || compare.length) && fight.count > 1" flex items-center gap-1 whitespace-nowrap class="hint max-sm:hidden"><i w-3 border-t-2 border-dashed border-muted></i>{{ t('analysis.teamAverage') }}</span>
                <span flex-1></span>
                <button v-if="compare.length" type="button" class="btn" py-0.5 text-xs whitespace-nowrap @click="compareIds = []">{{ t('analysis.clearComparison') }}</button>
                <button v-if="view || trendY" type="button" class="btn" py-0.5 text-xs whitespace-nowrap @click="unzoom">{{ t('analysis.resetZoom') }}</button>
                <button v-if="range" type="button" class="btn" py-0.5 text-xs whitespace-nowrap @click="range = null">{{ rangeText }}{{ t('common.space') }}{{ t('analysis.clearRange') }}</button>
                <span v-else-if="!compare.length && !view && !trendY" class="hint max-sm:hidden">{{ t('analysis.chartHint') }}</span>
              </div>
              <p v-if="leftOut.breaks" class="hint" px-3 data-left-out>{{ t('chart.breaksLeftOut', { n: fmt(leftOut.breaks) }) }}</p>
              <TrendChart
                h-64
                class="@4xl:h-80 short:h-48"
                :fight="fight"
                :who="who"
                :compare="compare"
                :range="range"
                :best="numbers?.best ?? null"
                :smooth-secs="smoothSecs"
                :view="view"
                :y-view="trendY"
                @range="(r) => (range = r)"
                @view="(v) => (view = v)"
                @y-view="(v) => (trendY = v)"
              />
            </section>
          </TabsContent>

          <!-- Of one player: with our whole side shown, a word on picking one. -->
          <TabsContent v-for="key in who ? [] : ONE" :key="key" :value="key" class="card">
            <p class="empty">{{ wide ? t('analysis.pickPlayer') : t('analysis.pickPlayerRoster') }}</p>
          </TabsContent>

          <TabsContent v-if="who" value="skills" class="card" flex flex-col>
            <div class="card-head">
              <h2 class="card-title">{{ t('analysis.skillContribution') }}</h2>
              <span class="hint" truncate>{{ rangeText ?? t('analysis.wholeFight') }}{{ t('common.sep') }}{{ t('analysis.tapSkillSeeEach') }}</span>
            </div>
            <!-- With pets: whose each skill is, on its color mark. -->
            <SkillBars :rows="skills" :owners="!!who.parts" :whole="whole" @pick="pickSkill" />
          </TabsContent>

          <TabsContent v-if="who" value="hits" class="card" flex flex-col>
            <div class="card-head" justify-start>
              <h2 class="card-title">{{ t('analysis.hitAnalysis') }}</h2>
              <span class="hint max-sm:hidden" truncate>{{ t('analysis.hitDotsHint') }}</span>
              <span flex-1></span>
              <button v-if="view || hitsY" type="button" class="btn" py-0.5 text-xs whitespace-nowrap @click="unzoom">{{ t('analysis.resetZoom') }}</button>
            </div>
            <p v-if="hitLog?.hitsLeftOut" class="hint" px-2 data-left-out>{{ t('analysis.hitsLeftOut', { n: fmt(hitLog.hitsLeftOut) }) }}</p>
            <p v-if="leftOut.breaks" class="hint" px-2 data-left-out>{{ t('chart.breaksLeftOut', { n: fmt(leftOut.breaks) }) }}</p>
            <p v-if="hitLog?.effectsLeftOut" class="hint" px-2 data-left-out>{{ t('analysis.effectsLeftOut', { n: fmt(hitLog.effectsLeftOut) }) }}</p>
            <HitCauses
              v-if="hitLog && hitLog.hits.length"
              :fight="fight"
              :who="who"
              :log="hitLog"
              :range="range"
              :name-of="nameOf"
              :skill="hitSkill"
              :view="view"
              :y-view="hitsY"
              @clear-skill="hitSkill = null"
              @view="(v) => (view = v)"
              @y-view="(v) => (hitsY = v)"
            />
            <p v-else class="empty">{{ host(hitNote) }}</p>
          </TabsContent>

          <TabsContent v-if="who" value="rotation" class="card" flex flex-col>
            <div class="card-head" justify-start>
              <h2 class="card-title">{{ t('analysis.skillTimeline') }}</h2>
              <span class="hint max-sm:hidden" truncate>{{ t('analysis.castLinesHint') }}</span>
              <span flex-1></span>
              <button v-if="view" type="button" class="btn" py-0.5 text-xs whitespace-nowrap @click="unzoom">{{ t('analysis.resetZoom') }}</button>
            </div>
            <p v-if="leftOut.casts" class="hint" px-2 data-left-out>{{ t('chart.castsLeftOut', { n: fmt(leftOut.casts) }) }}</p>
            <Rotation v-if="lanes.length" :fight="fight" :lanes="lanes" :color="who.color" :gaps="numbers?.gaps ?? []" :range="range" :view="view" @view="(v) => (view = v)" />
            <p v-else class="empty">{{ t('analysis.noCastRecordTop', { name: who.name }) }}</p>
          </TabsContent>
        </div>
      </TabsRoot>
    </div>
  </main>
</template>
