<script setup lang="ts">
// The character's quests (as the game's quest log lists them) and part-time jobs: how far each is, who gives it and
// by when it must be done. As last told: the game tells the log whole when a character enters a zone, and each
// change after; what was last heard is kept per character (the newest first), so others show as when last played.
import { useIntervalFn } from '@vueuse/core'
import { computed, onMounted, ref } from 'vue'
import ProgressRing from '@/components/progress/ProgressRing.vue'
import { arbeitBoard, DIFFICULTY, STATUS, type ArbeitRow } from '@/lib/arbeit'
import { when } from '@/lib/format'
import { N, t } from '@/lib/i18n'
import { useNarrow } from '@/lib/media'
import { until } from '@/lib/missions'
import { questLog, questProgress } from '@/lib/quests'
import { useTabSwipe } from '@/lib/tabSwipe'
import { useNamesStore } from '@/stores/names'
import { useProgressStore } from '@/stores/progress'

const store = useProgressStore()
const names = useNamesStore()
onMounted(() => void store.load())

const now = ref(Date.now() / 1000)
useIntervalFn(() => (now.value = Date.now() / 1000), 30_000)

const pick = ref<string | null>(null)
const chars = computed(() => store.progress.characters)
const char = computed(() => chars.value.find((c) => c.name === pick.value) ?? chars.value[0])

/** On a phone one card shows at a time, picked by its tab (or by swiping sideways); wider, both show side by side. */
const TABS = [
  { key: 'quests', title: N('任務') },
  { key: 'arbeit', title: N('兼職') },
] as const
const tab = ref<(typeof TABS)[number]['key']>('quests')
const pageEl = ref<HTMLElement | null>(null)
useTabSwipe(
  pageEl,
  TABS.map((x) => x.key),
  tab,
  useNarrow(),
)

const log = computed(() => {
  const r = char.value?.records
  return r ? questLog(r, names.names, now.value) : null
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

/** A job's line on hover: who gives it, where, how hard, and by when it must be done. */
function jobHint(j: ArbeitRow) {
  const by = j.status === 'accepted' && j.deadline ? t('，{time}內完成', { time: until(j.deadline, now.value) }) : ''
  return [j.npc, j.place, t(DIFFICULTY[j.difficulty])].filter(Boolean).join('・') + by
}
const pct = (x: number) => `${Math.round(x * 100)}%`
</script>

<template>
  <main ref="pageEl" class="page" min-h-0 overflow-auto p-2 flex flex-col gap-1.5>
    <p v-if="!char" class="empty" h-full grid place-items-center text-center>
      {{ t('還沒有任務資料：進遊戲後換一次區域（或傳送）就會出現。') }}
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
      <Teleport defer to="#topbar-page">
        <span class="hint" whitespace-nowrap data-updated>{{
          t('最後更新 {time}', { time: when(char.records?.updated || char.updated) })
        }}</span>
      </Teleport>
      <div class="card sm:hidden" shrink-0 p-1 grid grid-cols-2 gap-1 role="tablist" data-tabs>
        <button
          v-for="tb in TABS"
          :key="tb.key"
          role="tab"
          rounded
          py-1.5
          text-sm
          :aria-selected="tab === tb.key"
          :class="tab === tb.key ? 'bg-raised text-accent font-semibold' : 'text-muted'"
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
              {{ t('任務') }} <span v-if="log" tabular-nums>{{ questCount }}</span>
            </h2>
          </div>
          <div flex-1 min-h-0 overflow-y-auto data-scroll>
            <p v-if="!log" class="hint" px-3 pb-2>{{ t('還沒有任務資料：這個角色換一次區域後就會出現。') }}</p>
            <p v-else-if="!log.length" class="hint" px-3 pb-2 data-empty>{{ t('目前沒有任務。') }}</p>
            <template v-else>
              <section v-for="g in log" :key="g.key" pb-2 :data-group="g.key">
                <h3 px-3 pt-1 pb-1 text-xs font-semibold text-muted>
                  {{ t(g.title) }} <span tabular-nums>{{ g.rows.length }}</span>
                </h3>
                <ul flex flex-col gap-1.5 px-2>
                  <li
                    v-for="q in g.rows"
                    :key="q.instance"
                    rounded
                    border
                    border-line
                    px-2.5
                    py-2
                    min-w-0
                    :class="q.status === 'done' ? 'opacity-60' : ''"
                    :title="q.description"
                    data-quest
                  >
                    <div flex items-baseline gap-2>
                      <b flex-1 min-w-0 text-sm break-words data-title>{{ q.title }}</b>
                      <span
                        v-if="q.deadline"
                        shrink-0
                        text-xs
                        tabular-nums
                        :class="q.expired ? 'text-warn' : 'text-muted'"
                        data-deadline
                      >
                        {{ q.expired ? t('已截止') : t('剩餘 {time}', { time: until(q.deadline, now) }) }}
                      </span>
                    </div>
                    <p v-if="q.stepTitle || q.npc" class="hint" text-xs break-words>
                      {{ [q.npc, q.stepTitle].filter(Boolean).join('・') }}
                    </p>
                    <ul v-if="q.status === 'accepted' && q.objectives.length" mt-1 flex flex-col gap-1>
                      <li v-for="(o, i) in q.objectives" :key="i" text-xs data-objective>
                        <div flex items-baseline gap-2>
                          <span flex-1 min-w-0 break-words :class="o.done ? 'text-muted' : ''">{{ o.text }}</span>
                          <span shrink-0 tabular-nums :class="o.done ? 'text-good' : ''"
                            >{{ o.count }}<template v-if="o.goal">/{{ o.goal }}</template></span
                          >
                        </div>
                        <div v-if="o.goal" h-1 rounded bg-raised overflow-hidden mt-0.5>
                          <div
                            h-full
                            :class="o.done ? 'bg-good' : 'bg-accent'"
                            :style="{ width: pct(Math.min(1, o.count / o.goal)) }"
                          />
                        </div>
                      </li>
                    </ul>
                    <p v-else-if="q.status === 'open' && q.description" class="hint" text-xs mt-0.5 break-words>
                      {{ q.description }}
                    </p>
                    <span class="sr-only" data-progress>{{ pct(questProgress(q)) }}</span>
                  </li>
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
              {{ t('兼職') }} <span v-if="arbeit" tabular-nums>{{ arbeitCount }}</span>
            </h2>
          </div>
          <div flex-1 min-h-0 overflow-y-auto data-scroll>
            <p v-if="!arbeit" class="hint" px-3 pb-2>{{ t('還沒有兼職資料：這個角色換一次區域後就會出現。') }}</p>
            <template v-else>
              <p v-if="arbeit.stale" class="hint" px-3 pb-1 text-warn>
                {{ t('兼職板已刷新，要等這個角色上線後才會更新。') }}
              </p>
              <ul px-3 pb-3 grid grid-cols-3 auto-rows-fr gap-2>
                <ProgressRing
                  v-for="j in arbeit.rows"
                  :key="j.quest"
                  data-arbeit
                  :title="j.title"
                  :sub="j.npc || j.place"
                  :hint="jobHint(j)"
                  :count="j.status === 'done' ? 1 : j.status === 'accepted' ? 0.5 : 0"
                  :goal="1"
                  :label="j.status === 'accepted' ? t(STATUS.accepted) : undefined"
                  :rewarded="j.rewarded"
                />
              </ul>
            </template>
          </div>
          <p v-if="arbeit?.next" class="hint" px-3 pt-1 pb-2 text-right data-reset>
            {{ t('{time}後刷新', { time: until(arbeit.next, now) }) }}
          </p>
        </section>
      </div>
    </template>
  </main>
</template>
