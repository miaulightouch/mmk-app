<script setup lang="ts">
// Our characters' daily and weekly missions: how far each is, whether its reward was taken, and when they start over.
// The game tells it whole each time a character enters a zone, and each change after; what was last heard is kept
// per character (the newest first), so others show as they were when last played. Past a reset, counts show as zero.
// Missions that need a membership are marked, and can be left out. When it was last heard goes in the top bar.
import { useIntervalFn } from '@vueuse/core'
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { accountMemberships, missionList, until, type Kind } from '@/lib/missions'
import { abyssWeek, blackHoles, raidRows, summonBarrier } from '@/lib/records'
import { arbeitBoard, DIFFICULTY, STATUS, type ArbeitRow } from '@/lib/arbeit'
import { barterBoard, type BarterRow } from '@/lib/barter'
import { iconUrl } from '@/lib/backend'
import Toggle from '@/components/ui/Toggle.vue'
import ProgressRing from '@/components/progress/ProgressRing.vue'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import { useProgressStore } from '@/stores/progress'
import { when } from '@/lib/format'
import { N, t } from '@/lib/i18n'

// Tiles, three to a line, every one as tall as the tallest; or, in a card too small for them, lines of a bar each.
const GRID = 'px-3 pb-3 grid grid-cols-3 auto-rows-fr gap-2'
const LINES = 'px-3 pb-3 grid grid-cols-[repeat(auto-fill,minmax(11rem,1fr))] gap-1'

/**
 * The cards whose rings do not fit show lines instead. The cards of a row are as tall as the tallest; the rows
 * share the page's height as their content needs (a row with room to spare lends it), and only when even lines do
 * not fit does the page scroll. No card scrolls.
 */
const compact = reactive<Record<string, boolean>>({})
const grid = (kind: string) => (compact[kind] ? LINES : GRID)
const cards = ref<HTMLElement>()
const rows = ref<{ gridTemplateRows?: string; minHeight?: string }>({})
let fitting = false
let again = false
async function refit() {
  const box = cards.value
  if (!box) return
  if (fitting) {
    again = true
    return
  }
  fitting = true
  try {
    const shown = [...box.querySelectorAll<HTMLElement>(':scope > section')].filter((s) => s.offsetParent)
    const kinds = shown.map((s) => s.dataset.kind!)
    // Each card's height in either mode, laid out at its natural height.
    rows.value = { gridTemplateRows: 'none' }
    box.style.alignItems = 'start'
    const need: Record<string, [number, number]> = {}
    for (const mode of [false, true]) {
      kinds.forEach((k) => (compact[k] = mode))
      await nextTick()
      for (const s of shown) (need[s.dataset.kind!] ??= [0, 0])[+mode] = Math.ceil(s.getBoundingClientRect().height)
    }
    box.style.alignItems = ''
    // The cards by row, as the grid places them.
    const lines = new Map<number, string[]>()
    for (const s of shown) lines.set(s.offsetTop, [...(lines.get(s.offsetTop) ?? []), s.dataset.kind!])
    const byRow = [...lines.entries()].sort((x, y) => x[0] - y[0]).map(([, ks]) => ks)
    const gap = parseFloat(getComputedStyle(box).rowGap) || 0
    const room = box.clientHeight - gap * (byRow.length - 1)
    // The most rings that fit: try every choice of modes (four cards at most), fewest lines first.
    let best: { lined: Set<string>; heights: number[] } | null = null
    for (let m = 0; m < 1 << kinds.length; m++) {
      const lined = new Set(kinds.filter((_, i) => m & (1 << i)))
      const heights = byRow.map((ks) => Math.max(...ks.map((k) => need[k]?.[+lined.has(k)] ?? 0)))
      if (heights.reduce((x, y) => x + y, 0) > room) continue
      if (!best || lined.size < best.lined.size) best = { lined, heights }
    }
    if (best) {
      const { lined, heights } = best
      kinds.forEach((k) => (compact[k] = lined.has(k)))
      rows.value = { gridTemplateRows: heights.map((h) => `minmax(${h}px, ${h}fr)`).join(' ') }
    } else {
      // Not even lines fit: the rows take what they need, and the page scrolls.
      const heights = byRow.map((ks) => Math.max(...ks.map((k) => need[k]?.[1] ?? 0)))
      rows.value = {
        gridTemplateRows: heights.map((h) => `${h}px`).join(' '),
        minHeight: `${heights.reduce((x, y) => x + y, 0) + gap * (byRow.length - 1)}px`,
      }
    }
  } finally {
    fitting = false
  }
  if (again) {
    again = false
    await refit()
  }
}
const ro = new ResizeObserver(() => void refit())
watch(cards, (el, old) => {
  if (old) ro.unobserve(old)
  if (el) ro.observe(el.parentElement!)
})
onBeforeUnmount(() => ro.disconnect())

const store = useProgressStore()
const names = useNamesStore()
onMounted(() => void store.load())

const now = ref(Date.now() / 1000)
useIntervalFn(() => (now.value = Date.now() / 1000), 30_000)

const pick = ref<string | null>(null)
/** On a phone one card shows at a time, picked by its tab; wider, they all show side by side as they fit. */
const TABS = [
  { key: 'daily', title: N('每日') },
  { key: 'weekly', title: N('每週') },
  { key: 'records', title: N('副本') },
  { key: 'arbeit', title: N('兼職') },
  { key: 'barter', title: N('以物易物') },
] as const
const tab = ref<(typeof TABS)[number]['key']>('daily')
/** Leave out the missions that need a membership the account lacks: the setting, switched here too. */
const prefs = usePrefsStore()
const noMembership = computed({
  get: () => prefs.hideMembershipMissions,
  set: (v: boolean) => void prefs.setPrefs({ hideMembershipMissions: v }),
})
const chars = computed(() => store.progress.characters)
const char = computed(() => chars.value.find((c) => c.name === pick.value) ?? chars.value[0])

/** The account's, from whichever character told them last. */
const memberships = computed(() => accountMemberships(chars.value))

/** Some mission needs a membership the account does not have: only then can they be left out. */
const lacking = computed(() => {
  const c = char.value
  if (!c) return false
  return KINDS.some((k) =>
    missionList(c, k.kind, names.names.missions, now.value, { memberships: memberships.value }).rows.some(
      (m) => m.locked,
    ),
  )
})

const KINDS: { kind: Kind; title: string }[] = [
  { kind: 'daily', title: N('每日任務') },
  { kind: 'weekly', title: N('每週任務') },
]
const lists = computed(() => {
  const c = char.value
  if (!c) return []
  return KINDS.map((k) => ({
    ...k,
    list: missionList(c, k.kind, names.names.missions, now.value, {
      noMembership: lacking.value && noMembership.value,
      memberships: memberships.value,
    }),
    milestones: k.kind === 'daily' ? c.dailyMilestones : c.weeklyMilestones,
  })).map((l) => ({ ...l, breakAt: membershipBreak(l.list.rows) }))
})

/** The abyss groups on one line: three, or four when there are four. */
const abyssCols = (n: number) => (n === 4 ? { gridTemplateColumns: 'repeat(4, minmax(0, 1fr))' } : undefined)

const fieldIcon = (name: string) => (name ? iconUrl('field', name) : undefined)

/** Missions needing a membership after the others, together. */
function ordered<T extends { membership: string }>(rows: T[]): T[] {
  return [...rows.filter((r) => !r.membership), ...rows.filter((r) => r.membership)]
}

/**
 * Where (in `ordered`) the membership missions start a line of their own: only where they would otherwise be
 * split over two lines and fit on one (-1: nowhere).
 */
function membershipBreak(rows: { membership: string }[]): number {
  const m = rows.filter((r) => r.membership).length
  const n = rows.length - m
  return n % 3 !== 0 && (n % 3) + m > 3 && m <= 3 ? n : -1
}

const records = computed(() => {
  const r = char.value?.records
  if (!r) return null
  const n = names.names
  return {
    raids: raidRows(r, n),
    abyss: abyssWeek(r, n, now.value),
    holes: blackHoles(r),
    summon: summonBarrier(r, n),
  }
})

/** Done of the records' rows: those with nothing left to take. */
const recordsDone = computed(() => {
  const r = records.value
  if (!r) return ''
  const full = [
    ...r.raids.map((g) => g.taken >= g.max),
    ...(r.abyss ? [r.abyss.taken >= r.abyss.max] : []),
    ...(r.holes ? [r.holes.today.used >= r.holes.today.max] : []),
    ...(r.summon ? [r.summon.used >= r.summon.max] : []),
  ]
  return `${full.filter(Boolean).length}/${full.length}`
})

const arbeit = computed(() => {
  const r = char.value?.records
  return r ? arbeitBoard(r, names.names, now.value) : null
})

/** A job's line on hover: who gives it, where, how hard, and by when it must be done. */
function jobHint(j: ArbeitRow) {
  const by = j.status === 'accepted' && j.deadline ? t('，{time}內完成', { time: until(j.deadline, now.value) }) : ''
  return [j.npc, j.place, t(DIFFICULTY[j.difficulty])].filter(Boolean).join('・') + by
}

/** The barter shops of the cycle picked in the card (the weekly ones first: they are the ones to plan). */
const barterCycle = ref<'weekly' | 'daily'>('weekly')
const CYCLES = [
  { key: 'weekly', title: N('每週') },
  { key: 'daily', title: N('每日') },
] as const
const barter = computed(() => {
  const c = char.value
  if (!c?.records?.barter) return null
  return barterBoard(c, names.names.barterShops, barterCycle.value, now.value)
})

const barterTitle = (r: BarterRow) => (r.item || t('（名稱未知）')) + (r.amount > 1 ? ` ×${r.amount}` : '')
/** A product's line on hover: what it costs, who the limit counts for, and a condition it may have. */
function barterHint(r: BarterRow) {
  const limit = !r.limit
    ? t('不限購')
    : r.scope === 'account'
      ? t('每個帳號限購 {n} 次', { n: r.limit })
      : t('每個角色限購 {n} 次', { n: r.limit })
  return [`${r.price} ${r.priceItem}`, limit, r.conditional ? t('需符合購買條件') : ''].filter(Boolean).join('・')
}

function tabCount(key: string) {
  if (key === 'records') return recordsDone.value
  if (key === 'barter') return barter.value ? `${barter.value.open}/${barter.value.total}` : ''
  if (key === 'arbeit') return arbeit.value ? `${arbeit.value.done}/${arbeit.value.rows.length}` : ''
  const l = lists.value.find((x) => x.kind === key)
  return l ? `${l.list.done}/${l.list.rows.length}` : ''
}

function summary(l: (typeof lists.value)[number]) {
  return l.list.reset ? t('{time}後重置', { time: until(l.list.reset, now.value) }) : ''
}

const refitAll = () => void nextTick(refit)
watch([() => store.progress, pick, noMembership, tab], refitAll, { deep: true })
</script>

<template>
  <main class="page" min-h-0 overflow-auto p-2 flex flex-col gap-1.5>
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
        <label v-if="lacking" ml-auto flex items-center gap-2 text-xs text-muted cursor-pointer data-hide-membership>
          {{ t('隱藏會員任務') }}
          <Toggle v-model="noMembership" :label="t('隱藏會員任務')" />
        </label>
      </div>
      <Teleport defer to="#topbar-page">
        <span class="hint" whitespace-nowrap data-updated>{{
          t('最後更新 {time}', { time: when(char.updated) })
        }}</span>
      </Teleport>
      <div class="card sm:hidden" shrink-0 p-1 grid grid-cols-5 gap-1 role="tablist" data-tabs>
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
      <div ref="cards" flex-1 min-h-0 grid gap-1.5 sm:grid-cols-2 xl:grid-cols-4 :style="rows">
        <section
          v-for="l in lists"
          :key="l.kind"
          class="card"
          :class="tab === l.kind ? '' : 'max-sm:hidden'"
          min-w-0
          min-h-0
          flex
          flex-col
          :data-kind="l.kind"
          max-sm:pt-2
        >
          <div class="card-head max-sm:hidden">
            <h2 class="card-title">
              {{ t(l.title) }} <span tabular-nums data-done>{{ l.list.done }}/{{ l.list.rows.length }}</span>
            </h2>
          </div>
          <div class="fit-body" data-scroll>
            <p v-if="l.list.stale" class="hint" px-3 pb-1 text-warn>
              {{ t('已重置，進度要等這個角色上線後才會更新。') }}
            </p>
            <ul :class="grid(l.kind)">
              <ProgressRing
                :compact="compact[l.kind]"
                v-for="(m, i) in ordered(l.list.rows)"
                :key="m.key"
                :class="i === l.breakAt ? 'col-start-1' : ''"
                :warn="m.count === 0 && !m.locked"
                data-mission
                :title="m.title"
                :hint="m.description"
                :count="m.count"
                :goal="m.goal"
                :rewarded="m.rewarded"
                :membership="m.membership || undefined"
                :locked="m.locked"
              />
            </ul>
          </div>
          <p v-if="summary(l)" class="hint" px-3 pt-1 pb-2 text-right data-reset>{{ summary(l) }}</p>
        </section>
        <section
          class="card"
          :class="tab === 'records' ? '' : 'max-sm:hidden'"
          min-w-0
          min-h-0
          flex
          flex-col
          max-sm:pt-2
          data-kind="records"
        >
          <div class="card-head max-sm:hidden">
            <h2 class="card-title">
              {{ t('副本') }} <span tabular-nums>{{ recordsDone }}</span>
            </h2>
          </div>
          <div class="fit-body" data-scroll>
            <p v-if="!records" class="hint" px-3 pb-2>{{ t('還沒有副本資料：這個角色換一次區域後就會出現。') }}</p>
            <template v-else>
              <h3 class="hint" px-3 pt-1 pb-1.5 font-semibold>{{ t('團隊副本') }}</h3>
              <ul :class="grid('records')">
                <ProgressRing
                  :compact="compact.records"
                  v-for="g in records.raids"
                  :key="g.key"
                  data-raid
                  :title="g.name"
                  :image="g.icon ? iconUrl('raid', g.icon) : undefined"
                  image-pos="60% 20%"
                  :count="g.taken"
                  :goal="g.max"
                  :rewarded="g.taken >= g.max"
                />
                <li v-if="!records.raids.length" class="hint">{{ t('沒有紀錄') }}</li>
              </ul>
              <h3 class="hint" mx-3 pt-2 pb-1.5 border-t border-line font-semibold>{{ t('狩獵區') }}</h3>
              <ul :class="grid('records')">
                <template v-if="records.holes">
                  <ProgressRing
                    :compact="compact.records"
                    data-black-hole
                    :title="t('黑色坑洞')"
                    :label="t('本日 {used}/{max}', records.holes.today)"
                    :image="fieldIcon(names.names.dimensionHoleIcon)"
                    image-pos="glyph"
                    :hint="t('地下與深層的黑色坑洞共用次數')"
                    :count="records.holes.today.used"
                    :goal="records.holes.today.max"
                    :rewarded="records.holes.today.used >= records.holes.today.max"
                  />
                  <ProgressRing
                    :compact="compact.records"
                    data-black-hole
                    :title="t('黑色坑洞')"
                    :label="t('本週 {used}/{max}', records.holes.total)"
                    :image="fieldIcon(names.names.dimensionHoleIcon)"
                    image-pos="glyph"
                    :hint="t('地下與深層的黑色坑洞共用次數')"
                    :count="records.holes.total.used"
                    :goal="records.holes.total.max"
                    :rewarded="records.holes.total.used >= records.holes.total.max"
                  />
                </template>
                <ProgressRing
                  :compact="compact.records"
                  v-if="records.summon"
                  data-summon
                  :title="t('召喚結界')"
                  :image="fieldIcon(names.names.summonCircleIcon)"
                  image-pos="glyph"
                  :label="t('本週 {used}/{max}', records.summon)"
                  :count="records.summon.used"
                  :goal="records.summon.max"
                  :rewarded="records.summon.used >= records.summon.max"
                />
                <li v-if="!records.holes && !records.summon" class="hint" col-span-3>{{ t('沒有紀錄') }}</li>
              </ul>
              <template v-if="records.abyss">
                <h3 class="hint" mx-3 pt-2 pb-1.5 border-t border-line font-semibold flex items-baseline gap-2>
                  {{ records.abyss.name }}
                  <span ml-auto font-normal data-abyss-week
                    >{{ t('每週獎勵') }}
                    <span tabular-nums :class="records.abyss.taken >= records.abyss.max ? '' : 'text-text'"
                      >{{ records.abyss.taken }}/{{ records.abyss.max }}</span
                    ></span
                  >
                </h3>
                <ul
                  :class="grid('records')"
                  :style="compact.records ? undefined : abyssCols(records.abyss.groups.length)"
                >
                  <ProgressRing
                    :compact="compact.records"
                    v-for="g in records.abyss.groups"
                    :key="g.key"
                    data-abyss
                    :title="g.name"
                    :count="g.best ? 1 : 0"
                    :goal="1"
                    :image="g.icon ? iconUrl('abyss', g.icon) : undefined"
                    image-pos="85% 50%"
                    :label="g.best?.name ?? t('無')"
                    :color="g.best?.color || undefined"
                    :rewarded="!g.best"
                    :hint="g.best ? t('最高通關：{name}', { name: g.best.name }) : t('還沒通關')"
                  />
                </ul>
              </template>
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
              {{ t('兼職') }} <span v-if="arbeit" tabular-nums>{{ arbeit.done }}/{{ arbeit.rows.length }}</span>
            </h2>
          </div>
          <div class="fit-body" data-scroll>
            <p v-if="!arbeit" class="hint" px-3 pb-2>{{ t('還沒有兼職資料：這個角色換一次區域後就會出現。') }}</p>
            <template v-else>
              <p v-if="arbeit.stale" class="hint" px-3 pb-1 text-warn>
                {{ t('兼職板已刷新，要等這個角色上線後才會更新。') }}
              </p>
              <ul :class="grid('arbeit')">
                <ProgressRing
                  :compact="compact.arbeit"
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
        <section
          class="card"
          :class="tab === 'barter' ? '' : 'max-sm:hidden'"
          min-w-0
          min-h-0
          flex
          flex-col
          max-sm:pt-2
          data-kind="barter"
        >
          <div class="card-head" flex items-center gap-2>
            <h2 class="card-title max-sm:hidden">
              {{ t('以物易物') }} <span v-if="barter" tabular-nums>{{ barter.open }}/{{ barter.total }}</span>
            </h2>
            <div ml-auto flex gap-1 role="group">
              <button
                v-for="cy in CYCLES"
                :key="cy.key"
                class="btn"
                :class="barterCycle === cy.key ? 'border-accent text-accent' : ''"
                :aria-pressed="barterCycle === cy.key"
                @click="barterCycle = cy.key"
              >
                {{ t(cy.title) }}
              </button>
            </div>
          </div>
          <div class="fit-body" data-scroll>
            <p v-if="!barter" class="hint" px-3 pb-2>{{ t('還沒有以物易物資料：這個角色換一次區域後就會出現。') }}</p>
            <template v-else>
              <template v-for="(g, i) in barter.groups" :key="g.npc + g.name">
                <h3 class="hint" pb-1.5 font-semibold :class="i ? 'mx-3 pt-2 border-t border-line' : 'px-3 pt-1'">
                  {{ g.name }}
                </h3>
                <ul :class="grid('barter')">
                  <ProgressRing
                    v-for="r in g.rows"
                    :key="r.key"
                    :compact="compact.barter"
                    data-barter
                    :title="barterTitle(r)"
                    :sub="`${r.price} ${r.priceItem}`"
                    :hint="barterHint(r)"
                    :count="r.limit ? r.left : 1"
                    :goal="r.limit || 1"
                    :label="r.limit ? undefined : t('不限')"
                    :rewarded="r.left === 0"
                  />
                </ul>
              </template>
              <p v-if="!barter.groups.length" class="hint" px-3 pb-2>{{ t('沒有紀錄') }}</p>
            </template>
          </div>
          <p v-if="barter?.reset" class="hint" px-3 pt-1 pb-2 text-right data-reset>
            {{ t('{time}後重置', { time: until(barter.reset, now) }) }}
          </p>
        </section>
      </div>
    </template>
  </main>
</template>

<style scoped>
/* A card's content takes the room its card has; it is laid out to fit, so nothing scrolls in it. */
.fit-body {
  flex: 1 1 auto;
  min-height: 0;
  overflow: hidden;
}
</style>
