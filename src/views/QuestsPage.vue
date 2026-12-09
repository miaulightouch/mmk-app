<script setup lang="ts">
// The character's quests (as the game's quest log lists them) and part-time jobs: how far each is, who gives it and
// by when it must be done. As last told: the game tells the log whole when a character enters a zone, and each
// change after; what was last heard is kept per character (the newest first), so others show as when last played.
import { useIntervalFn } from '@vueuse/core'
import { computed, onMounted, ref } from 'vue'
import PageMeta from '@/components/PageMeta.vue'
import QuestItem from '@/components/quests/QuestItem.vue'
import { arbeitBoard } from '@/lib/arbeit'
import { when } from '@/lib/format'
import { N, t, type Key } from '@/lib/i18n'
import { useNarrow } from '@/lib/media'
import { until } from '@/lib/missions'
import { arbeitLog, FILTERS, questLog, type QuestFilter } from '@/lib/quests'
import { useTabSwipe } from '@/lib/tabSwipe'
import { useCharacterStore } from '@/stores/character'
import { useNamesStore } from '@/stores/names'
import { useProgressStore } from '@/stores/progress'

const store = useProgressStore()
const names = useNamesStore()
const live = useCharacterStore()
onMounted(() => {
  void store.load()
  void names.loadSpots()
})

const now = ref(Date.now() / 1000)
useIntervalFn(() => {
  now.value = Date.now() / 1000
  // Places the app has seen since (an NPC walked past).
  void names.loadSpots()
}, 30_000)

const pick = ref<string | null>(null)
const chars = computed(() => store.progress.characters)
const char = computed(() => chars.value.find((c) => c.name === pick.value) ?? chars.value[0])

/** On a phone one card shows at a time, picked by its tab (or by swiping sideways); wider, both show side by side. */
const TABS = [
  { key: 'quests', title: N('quests.quests') },
  { key: 'arbeit', title: N('quests.partTimeJobs') },
] as const
const tab = ref<(typeof TABS)[number]['key']>('quests')
const pageEl = ref<HTMLElement | null>(null)
useTabSwipe(
  pageEl,
  TABS.map((x) => x.key),
  tab,
  useNarrow(),
)

/** The log's own filters by kind of quest, and the quests not accepted yet: those some quest falls under, one at a time. */
const filter = ref<QuestFilter | null>(null)
const everything = computed(() => {
  const r = char.value?.records
  return r ? questLog(r, names.names, now.value) : null
})
const filters = computed(() =>
  FILTERS.filter((f) =>
    everything.value?.some((g) => g.rows.some((q) => (f.key === 'open' ? q.status === 'open' : q.filter === f.key))),
  ),
)
const shown = computed(() => (filters.value.some((f) => f.key === filter.value) ? filter.value : null))
const log = computed(() => {
  const r = char.value?.records
  return r ? questLog(r, names.names, now.value, shown.value) : null
})
const questCount = computed(() => {
  const l = log.value
  if (!l) return ''
  return String(l.reduce((n, g) => n + g.rows.length, 0))
})
const arbeit = computed(() => {
  const r = char.value?.records
  return r ? arbeitBoard(r, names.names, now.value) : null
})
const arbeitCount = computed(() => (arbeit.value ? `${arbeit.value.done}/${arbeit.value.rows.length}` : ''))
const tabCount = (key: string) => (key === 'arbeit' ? arbeitCount.value : questCount.value)

/** The zone the picked character is in now (only while the game's told character is it). */
const here = computed(() => {
  const l = live.now
  return l && l.name === char.value?.name ? (names.zoneName(l.zone) ?? '') : ''
})
/** Where it stands in that zone (told once it moved; none for another character's). */
const at = computed(() => {
  const l = live.now
  return l && l.name === char.value?.name && l.zone != null && l.x != null && l.y != null
    ? { zone: l.zone, x: l.x, y: l.y }
    : null
})
const jobs = computed(() => (arbeit.value ? arbeitLog(arbeit.value, now.value, here.value, at.value) : null))
</script>

<template>
  <main ref="pageEl" class="page" min-h-0 overflow-auto p-2 flex flex-col gap-1.5>
    <p v-if="!char" class="empty" h-full grid place-items-center text-center>
      {{ t('common.noMissionData') }}
    </p>
    <template v-else>
      <div flex flex-wrap items-center gap-1.5>
        <button
          v-for="c in chars"
          :key="c.name"
          class="btn"
          :class="c.name === char.name ? 'border-accent text-accent' : ''"
          :aria-pressed="c.name === char.name"
          @click="pick = c.name"
        >
          {{ c.name }}
        </button>
      </div>
      <PageMeta data-updated>{{
        t('common.lastUpdated', { time: when(char.records?.updated || char.updated) })
      }}</PageMeta>
      <div class="tab-bar bleed-page sm:hidden" shrink-0 role="tablist" data-tabs>
        <button
          v-for="tb in TABS"
          :key="tb.key"
          role="tab"
          class="tab-item"
          :aria-selected="tab === tb.key"
          @click="tab = tb.key"
        >
          {{ t(tb.title) }} <span tabular-nums>{{ tabCount(tb.key) }}</span>
        </button>
      </div>
      <div flex-1 min-h-0 grid gap-1.5 sm:grid-cols-2>
        <section
          class="card"
          :class="tab === 'quests' ? '' : 'max-sm:hidden'"
          min-w-0
          min-h-0
          flex
          flex-col
          max-sm:pt-2
          data-kind="quests"
        >
          <div class="card-head max-sm:hidden">
            <h2 class="card-title">
              {{ t('quests.quests') }} <span v-if="log" tabular-nums>{{ questCount }}</span>
            </h2>
          </div>
          <div flex-1 min-h-0 overflow-y-auto data-scroll>
            <div v-if="filters.length" flex flex-wrap gap-1 px-3 pb-1 role="group" data-filters>
              <button
                v-for="f in [{ key: null, title: N('common.all') }, ...filters]"
                :key="f.key ?? 'all'"
                class="btn"
                text-xs
                :class="shown === f.key ? 'border-accent text-accent' : ''"
                :aria-pressed="shown === f.key"
                @click="filter = f.key"
              >
                {{ t(f.title) }}
              </button>
            </div>
            <p v-if="!log" class="hint" px-3 pb-2>{{ t('common.noMissionData') }}</p>
            <p v-else-if="!log.length" class="hint" px-3 pb-2 data-empty>{{ t('quests.empty') }}</p>
            <template v-else>
              <section v-for="g in log" :key="g.key" pb-2 :data-group="g.key">
                <h3 px-3 pt-1 pb-1 text-xs font-semibold text-muted>
                  {{ t(g.title) }} <span tabular-nums>{{ g.rows.length }}</span>
                </h3>
                <ul flex flex-col gap-1.5 px-2>
                  <QuestItem v-for="q in g.rows" :key="q.quest" :row="q" :now="now" />
                </ul>
              </section>
            </template>
          </div>
        </section>
        <section
          class="card"
          :class="tab === 'arbeit' ? '' : 'max-sm:hidden'"
          min-w-0
          min-h-0
          flex
          flex-col
          max-sm:pt-2
          data-kind="arbeit"
        >
          <div class="card-head max-sm:hidden">
            <h2 class="card-title">
              {{ t('quests.partTimeJobs') }} <span v-if="arbeit" tabular-nums>{{ arbeitCount }}</span>
            </h2>
          </div>
          <div flex-1 min-h-0 overflow-y-auto data-scroll>
            <p v-if="!arbeit" class="hint" px-3 pb-2>{{ t('quests.noJobData') }}</p>
            <template v-else>
              <p v-if="arbeit.stale" class="hint" px-3 pb-1 text-warn>
                {{ t('quests.boardRenewed') }}
              </p>
              <section v-for="g in jobs ?? []" :key="g.key" pb-2 :data-group="g.key">
                <h3 px-3 pt-1 pb-1 text-xs font-semibold text-muted>
                  {{ t(g.title) }} <span tabular-nums>{{ g.rows.length }}</span>
                </h3>
                <ul flex flex-col gap-1.5 px-2>
                  <QuestItem v-for="j in g.rows" :key="j.quest" :row="j" :now="now" />
                </ul>
              </section>
            </template>
          </div>
          <p v-if="arbeit?.next" class="hint" px-3 pt-1 pb-2 text-right data-reset>
            {{ t('quests.renewsIn', { time: until(arbeit.next, now) }) }}
          </p>
        </section>
      </div>
    </template>
  </main>
</template>
