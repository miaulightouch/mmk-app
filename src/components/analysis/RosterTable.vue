<script setup lang="ts">
// Who did how much, and the page's choice of whom to look at: a row per player over the span in view, drawn as the
// meter's ranking draws it (ActorBar: icon, star, name and damage on one bar; then share, DPS, critical rate). A tap on a row shows that player (the
// first row, our whole side); a tick draws the player on the DPS chart beside the others ticked. Above it, a
// search (names, jobs, pets' owners), which kind, which job, pets counted in their owners' rows (a row then opens
// to show its pets) and the small ones hidden: a field boss brings thirty players and their pets.
import { computed, ref, useTemplateRef } from 'vue'
import Icon from '@/components/Icon.vue'
import ActorBar, { RANK_TD, RANK_TH } from '@/components/meter/ActorBar.vue'
import { useColumnWidths } from '@/lib/columns'
import Select from '@/components/ui/Select.vue'
import { TEAM_LINES, total, type Fight, type Span, type Who } from '@/lib/analysis'
import { compact, fmt, pct } from '@/lib/format'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import { lang, N, t, type Key } from '@/lib/i18n'

const props = defineProps<{
  fight: Fight
  /** The fight's actors as listed: with pets in their owners when 設定 folds them. */
  list: Who[]
  /** Who our whole side is, e.g. "19 人＋11 召喚物". */
  side: string
  span: Span
  secs: number
}>()
/** Whom the page shows (null: our whole side), and whom the DPS chart compares. */
const focus = defineModel<number | null>('focus', { required: true })
const compare = defineModel<number[]>('compare', { required: true })
/** Pets in their owners' rows. */
/** A name tapped (after `focus` is set). */
const emit = defineEmits<{ pick: [] }>()
function choose(id: number | null) {
  focus.value = id
  emit('pick')
}

const names = useNamesStore()
/** Damage and DPS in full. */
const exact = ref(false)

const query = ref('')
type Kind = 'all' | 'players' | 'others'
const kind = ref<Kind>('all')
const KINDS: [Kind, Key][] = [
  ['all', N('common.all')],
  ['players', N('analysis.players')],
  ['others', N('analysis.summonsNpcs')],
]
const job = ref('')
/** Below this share a row is left out unless asked for. */
const SMALL = 0.01
/** In a long list, as 設定 › 顯示 says; the button under the list shows them. */
const prefs = usePrefsStore()
const hideSmall = ref(prefs.hideSmall && props.fight.actors.length > 12)
/** Owners whose pets are shown under them. */
const open = ref(new Set<number>())

const isPlayer = (w: Who) => w.kind === 'self' || w.kind === 'player'

interface Row {
  w: Who
  dmg: number
  share: number
  dps: number
  crit: number
  hits: number
  width: string
}
const teamDmg = computed(() => total(props.fight.team, props.span) || 1)
function row(w: Who, top: number): Row {
  const dmg = total(w.dmg, props.span)
  const hits = total(w.hits, props.span)
  return { w, dmg, share: dmg / teamDmg.value, dps: dmg / props.secs, crit: hits ? total(w.crits, props.span) / hits : 0, hits, width: (dmg / top) * 100 + '%' }
}

const ownerName = (w: Who) => (w.owner !== null ? (props.fight.actors.find((o) => o.id === w.owner)?.name ?? '') : '')
const words = (w: Who) => [w.name, w.job, ownerName(w), ...(w.parts ?? []).map((p) => p.name)].join(' ').toLowerCase()
const q = computed(() => query.value.trim().toLowerCase())
const matches = (w: Who) => !q.value || words(w).includes(q.value)
const ofJob = (w: Who) => !job.value || w.job === job.value

/** Players as listed (with their pets when folded); the others always one by one, pets folded or not. */
const players = computed(() => props.list.filter(isPlayer))
const others = computed(() => props.fight.actors.filter((w) => !isPlayer(w)))
const pool = (k: Kind) => (k === 'players' ? players.value : k === 'others' ? others.value : props.list)
/** Ticked to compare: listed whatever the filters, so every line on the chart has its row. */
const ticked = (w: Who) => compare.value.includes(w.id)
const counts = computed(() => {
  const n = (k: Kind) => pool(k).filter((w) => (matches(w) && ofJob(w)) || ticked(w)).length
  return { all: n('all'), players: n('players'), others: n('others') }
})
const jobs = computed(() => {
  const s = [...new Set(players.value.filter((w) => w.job).map((w) => w.job))].sort()
  return [{ value: '', text: t('analysis.jobAll') }, ...s.map((j) => ({ value: j, text: j }))]
})

const top = computed(() => Math.max(1, ...pool(kind.value).map((w) => total(w.dmg, props.span))))
/** Never hidden as small: ourselves and whoever is picked or ticked. */
const kept = (w: Who) => w.self || w.id === focus.value || ticked(w)
const passed = computed(() =>
  pool(kind.value)
    .map((w) => row(w, top.value))
    .filter((r) => (matches(r.w) && ofJob(r.w)) || ticked(r.w))
    .sort((a, b) => b.dmg - a.dmg),
)
// The pets and companions are all small: hidden only among the players.
const small = computed(() => (hideSmall.value && !q.value && kind.value !== 'others' ? passed.value.filter((r) => r.share < SMALL && !kept(r.w)) : []))
const rows = computed(() => passed.value.filter((r) => !small.value.includes(r)))

/** What a row with pets is made of: the player alone first, then the pets (scaled like the others). */
function partRows(w: Who): Row[] {
  const [own, ...pets] = (w.parts ?? []).map((p) => row(p, top.value))
  return own ? [own, ...pets.sort((a, b) => b.dmg - a.dmg)] : []
}
function toggleOpen(id: number) {
  const s = new Set(open.value)
  if (!s.delete(id)) s.add(id)
  open.value = s
}
function tick(id: number) {
  const c = compare.value
  compare.value = c.includes(id) ? c.filter((x) => x !== id) : [...c, id].slice(-TEAM_LINES)
}
const teamDps = computed(() => teamDmg.value / props.secs)

/** What ActorBar shows of an actor: its icon, its star (players), its damage. */
function barOf(w: Who, r: { dmg: number; width: string }, label = w.name) {
  const player = isPlayer(w)
  return {
    label,
    color: w.color,
    width: r.width,
    amount: exact.value ? fmt(r.dmg) : compact(r.dmg),
    amountTitle: fmt(r.dmg),
    jobIcon: player ? names.jobIcon(w.actor) : undefined,
    job: w.job,
    side: w.kind === 'pet' ? ('pet' as const) : w.kind === 'companion' ? ('companion' as const) : null,
    starName: player ? w.actor.name : null,
    self: w.self,
    auto: w.kind === 'self',
  }
}
// Short, in the same unit as the damage (萬, 億), as the ranking.
const dpsText = (n: number) => (exact.value ? fmt(n) : compact(n))

const SEG = 'px-2 py-0.5 rounded-md whitespace-nowrap cursor-pointer text-muted hover:text-text aria-pressed:(bg-raised text-strong) focus-visible:(outline-2 outline-accent/60)'
/** Every row shown, ours first and each owner's pets when open: what the number columns must fit. */
const shown = computed(() => rows.value.flatMap((r) => (r.w.parts && open.value.has(r.w.id) ? [r, ...partRows(r.w)] : [r])))
const critText = (r: Row) => (r.hits ? pct(r.crit) : '—')
/** As the meter's ranking: number columns as wide as their widest text, measured before each update is painted. */
const table = useTemplateRef('table')
const { widths } = useColumnWidths(
  table,
  () => [shown.value, teamDps.value, exact.value, lang.value],
  () => ({
    share: [t('common.share'), ...shown.value.map((r) => pct(r.share))],
    dps: ['DPS', dpsText(teamDps.value), ...shown.value.map((r) => dpsText(r.dps))],
    crit: [t('common.crit'), ...shown.value.map(critText)],
  }),
)
// As the meter's ranking's cells: rows 25 px (a 20 px bar and its line), 1 unit of padding a side.
const TH = `${RANK_TH} sticky top-0 z-1 bg-panel text-left whitespace-nowrap`
const TD = RANK_TD
const NUM = 'text-right'
const COL = {
  box: 'w-6',
  num: 'font-mono',
  crit: 'font-mono @max-xl:hidden',
}
const ROW = 'cursor-pointer hover:bg-white/5'
const BOX = 'shrink-0 size-4 grid place-items-center rounded-sm border-2 border-muted/50 cursor-pointer text-on-accent text-xs leading-none focus-visible:(outline-2 outline-accent/60)'
</script>

<template>
  <div flex flex-col min-h-0 class="@container">
    <!-- Sideways on a phone, the search and the filters share a line to leave room for rows. -->
    <div flex flex-col gap-1.5 px-2 pb-1.5 text-xs class="short:(flex-row flex-wrap items-center pt-1.5)">
      <div flex items-center gap-1.5 class="short:(flex-1 min-w-48)">
        <input v-model="query" type="search" class="field" flex-1 min-w-0 py-0.5 :placeholder="t('analysis.searchPlaceholder')" :aria-label="t('analysis.searchPlaceholder')" />
        <Select v-if="jobs.length > 2" v-model="job" :options="jobs" :label="t('analysis.job')" shrink-0 py-0.5 text-xs />
      </div>
      <div flex flex-wrap items-center gap-x-3 gap-y-1.5>
        <div role="group" :aria-label="t('analysis.type')" flex gap-0.5 p-0.5 rounded-lg border border-line bg-bg>
          <button v-for="[k, label] in KINDS" :key="k" type="button" :class="SEG" :aria-pressed="kind === k" @click="kind = k">
            {{ t(label) }}<span ml-1 opacity-60 font-mono>{{ counts[k] }}</span>
          </button>
        </div>
      </div>
    </div>
    <table ref="table" w-full table-fixed text-xs class="border-separate border-spacing-0">
      <thead>
        <tr text-muted>
          <th :class="[TH, COL.box]"><span sr-only>{{ t('analysis.compare') }}</span></th>
          <th :class="TH">{{ t('common.characterDamage') }}</th>
          <th :class="[TH, NUM, COL.num]" :style="widths.share" data-col="share">{{ t('common.share') }}</th>
          <th :class="[TH, NUM, COL.num]" :style="widths.dps" data-col="dps">DPS</th>
          <th :class="[TH, NUM, COL.crit]" :style="widths.crit" data-col="crit">{{ t('common.crit') }}</th>
        </tr>
      </thead>
      <tbody>
        <tr :class="[ROW, { 'bg-white/8': focus === null }]" tabindex="0" @click="choose(null)" @keydown.enter="choose(null)">
          <td :class="[TD, COL.box]"></td>
          <td :class="TD">
            <div flex items-center justify-between gap-1.5 h-5 px-1 rounded bg-raised text-shadow-sm>
              <span flex items-center gap-1.5 min-w-0><b shrink-0 text-sm font-semibold text-strong>{{ t('analysis.team') }}</b><span truncate text-muted>{{ side }}</span></span>
              <span shrink-0 font-mono text-strong cursor-pointer @click.stop="exact = !exact">{{ exact ? fmt(teamDmg) : compact(teamDmg) }}</span>
            </div>
          </td>
          <td :class="[TD, NUM, COL.num]"></td>
          <td :class="[TD, NUM, COL.num, 'cursor-pointer']" data-col="dps" @click.stop="exact = !exact">{{ dpsText(teamDps) }}</td>
          <td :class="[TD, NUM, COL.crit]"></td>
        </tr>
        <template v-for="r in rows" :key="r.w.id">
          <tr :class="[ROW, { 'bg-white/8': focus === r.w.id }]" tabindex="0" @click="choose(r.w.id)" @keydown.enter="choose(r.w.id)">
            <td :class="TD" @click.stop>
              <button
                type="button"
                role="checkbox"
                :aria-checked="compare.includes(r.w.id)"
                :aria-label="t('analysis.addToTrend', { name: r.w.name })"
                :class="BOX"
                :style="compare.includes(r.w.id) ? { background: r.w.color, borderColor: r.w.color } : undefined"
                @click="tick(r.w.id)"
              >
                <Icon v-if="compare.includes(r.w.id)" name="check" :size="12" />
              </button>
            </td>
            <td :class="TD">
              <ActorBar v-bind="barOf(r.w, r)" @amount="exact = !exact">
                <span v-if="ownerName(r.w)" flex min-w-0 shrink-2 font-normal text-xs text-muted :title="t('analysis.ownerSummon', { name: ownerName(r.w) })"><span truncate>{{ ownerName(r.w) }}</span>{{ t('analysis.possessive') }}</span>
                <button
                  v-if="r.w.parts"
                  type="button"
                  shrink-0 px-0.5 font-normal text-xs text-accent whitespace-nowrap cursor-pointer
                  :title="t('analysis.summonsN', { n: r.w.parts.length - 1 })"
                  :aria-expanded="open.has(r.w.id)"
                  @click.stop="toggleOpen(r.w.id)"
                  @keydown.enter.stop
                >
                  {{ open.has(r.w.id) ? '▾' : '▸' }}{{ r.w.parts.length - 1 }}
                </button>
              </ActorBar>
            </td>
            <td :class="[TD, NUM, COL.num]" data-col="share">{{ pct(r.share) }}</td>
            <td :class="[TD, NUM, COL.num, 'cursor-pointer']" data-col="dps" :title="fmt(r.dps)" @click.stop="exact = !exact">{{ dpsText(r.dps) }}</td>
            <td :class="[TD, NUM, COL.crit]" data-col="crit">{{ critText(r) }}</td>
          </tr>
          <template v-if="r.w.parts && open.has(r.w.id)">
            <tr
              v-for="(p, i) in partRows(r.w)"
              :key="p.w.id + ':' + i"
              :class="i ? [ROW, { 'bg-white/8': focus === p.w.id }] : ''"
              :tabindex="i ? 0 : undefined"
              @click="i && choose(p.w.id)"
              @keydown.enter="i && choose(p.w.id)"
            >
              <td :class="TD"></td>
              <td :class="TD" pl-6>
                <ActorBar v-bind="{ ...barOf(p.w, p, i ? p.w.name : t('analysis.self')), starName: null }" @amount="exact = !exact" />
              </td>
              <td :class="[TD, NUM, COL.num]" data-col="share">{{ pct(p.share) }}</td>
              <td :class="[TD, NUM, COL.num]" data-col="dps">{{ dpsText(p.dps) }}</td>
              <td :class="[TD, NUM, COL.crit]" data-col="crit">{{ critText(p) }}</td>
            </tr>
          </template>
        </template>
        <tr v-if="!rows.length">
          <td :class="TD" colspan="5" text-muted text-center py-2>{{ t('analysis.noMatches') }}</td>
        </tr>
      </tbody>
    </table>
    <button v-if="small.length" type="button" class="btn-ghost" self-center py-1.5 text-xs @click="hideSmall = false">{{ t('analysis.moreUnder1', { n: small.length }) }}</button>
  </div>
</template>
