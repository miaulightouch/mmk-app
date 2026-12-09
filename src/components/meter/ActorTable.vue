<script setup lang="ts">
// Our side ranked by damage (each row's bar: ActorBar). A row selects its actor for the detail table; the star
// marks a character as our own; a tap on the damage or DPS shows the numbers in full (touch screens have no hover for a title).
import { computed, ref, useTemplateRef } from 'vue'
import ActorBar, { RANK_TD, RANK_TH } from '@/components/meter/ActorBar.vue'
import PersonalOnlyNote from '@/components/PersonalOnlyNote.vue'
import { useColumnWidths } from '@/lib/columns'
import { compact, fmt, pct, rankCount } from '@/lib/format'
import { useMeterStore } from '@/stores/meter'
import { useNamesStore } from '@/stores/names'
import { lang, t } from '@/lib/i18n'

const meter = useMeterStore()
const names = useNamesStore()
/** Damage and DPS in full. */
const exact = ref(false)

const rows = computed(() => {
  const actors = meter.actors
  const top = actors.length ? actors[0]!.total || 1 : 1
  const sel = meter.selectedActor?.id
  return actors.map((a, i) => ({
    id: a.id,
    rank: i + 1,
    name: a.name,
    label: names.actorName(a),
    job: names.jobName(a),
    jobIcon: names.jobIcon(a),
    side: a.kind === 'pet' || a.pet ? ('pet' as const) : a.companion != null ? ('companion' as const) : null,
    auto: a.kind === 'self',
    self: meter.isSelf(a),
    selected: a.id === sel,
    color: meter.colorOf(a),
    width: Math.round((a.total / top) * 1000) / 10 + '%',
    amount: exact.value ? fmt(a.total) : compact(a.total),
    amountTitle: fmt(a.total),
    share: pct(a.share),
    // Short, in the same unit as the damage (萬, 億) in every row.
    dps: exact.value ? fmt(a.dps) : compact(a.dps),
    dpsTitle: fmt(a.dps),
    hits: fmt(a.hits),
    crit: a.hits ? pct(a.crits / a.hits) : '—',
    max: compact(a.maxHit),
  }))
})
// Number columns as wide as their widest text, measured before each update is painted (lib/columns.ts).
type Col = 'rank' | 'share' | 'dps' | 'hits' | 'crit' | 'max'
const table = useTemplateRef('table')
const { widths } = useColumnWidths(table, () => [rows.value, lang.value], () => {
  const col = (head: string, key: Col) => [head, ...rows.value.map((r) => String(r[key]))]
  return { rank: col('#', 'rank'), share: col(t('common.share'), 'share'), dps: col('DPS', 'dps'), hits: col(t('common.hits'), 'hits'), crit: col(t('common.crit'), 'crit'), max: col(t('common.max'), 'max') }
})

// The view sends the top ones only: with more on our side, how many there are and how many are listed.
const count = computed(() => rankCount(rows.value.length, meter.view?.actors.length ?? 0, meter.view?.actorCount ?? 0))

const TH = RANK_TH
// Numbers are never cut short: their columns are as wide as they are.
const TD = RANK_TD
const NUM = 'text-right font-mono'
const NAME = 'px-1 py-0.5 border-b border-line/60'
// Number columns are sized by widths; some give way to the name as the card narrows, whatever the window.
const COL = {
  rank: 'font-mono @max-lg:hidden',
  share: 'font-mono',
  dps: 'font-mono',
  hits: 'font-mono @max-xl:hidden',
  crit: 'font-mono @max-xl:hidden',
  max: 'font-mono @max-lg:hidden',
}
</script>

<template>
  <div class="card @container" flex flex-col overflow-hidden>
    <div class="card-head">
      <h2 class="card-title">{{ t('meter.damageRanking') }}</h2>
      <span text-xs text-muted>{{ count }}</span>
    </div>
    <PersonalOnlyNote v-if="meter.view?.personalOnly" mx-2 mb-1 shrink-0 />
    <!-- The header stays on top while the rows scroll; its own table, so the columns are fixed widths. -->
    <table ref="table" block overflow-auto w-full text-xs max-sm:max-h-96 short:max-h-60 class="border-separate border-spacing-0">
      <thead sticky top-0 z-1 table w-full table-fixed bg-panel>
        <tr text-muted text-left>
          <th :class="[TH, COL.rank]" :style="widths.rank" data-col="rank">#</th>
          <th :class="TH">{{ t('common.characterDamage') }}</th>
          <th :class="[TH, COL.share, 'text-right']" :style="widths.share" data-col="share">{{ t('common.share') }}</th>
          <th :class="[TH, COL.dps, 'text-right']" :style="widths.dps" data-col="dps">DPS</th>
          <th :class="[TH, COL.hits, 'text-right']" :style="widths.hits" data-col="hits">{{ t('common.hits') }}</th>
          <th :class="[TH, COL.crit, 'text-right']" :style="widths.crit" data-col="crit">{{ t('common.crit') }}</th>
          <th :class="[TH, COL.max, 'text-right']" :style="widths.max" data-col="max">{{ t('common.max') }}</th>
        </tr>
      </thead>
      <tbody table w-full table-fixed>
        <tr
          v-for="r in rows"
          :key="r.id"
          cursor-pointer
          class="hover:bg-white/5"
          :class="{ 'bg-white/8': r.selected }"
          @click="meter.selected = r.selected ? null : r.id"
        >
          <td :class="[TD, COL.rank, 'text-muted']" :style="widths.rank" data-col="rank">{{ r.rank }}</td>
          <!-- On a narrow card the other columns give way first. -->
          <td :class="NAME">
            <ActorBar
              :label="r.label"
              :color="r.color"
              :width="r.width"
              :amount="r.amount"
              :amount-title="r.amountTitle"
              :job-icon="r.jobIcon"
              :job="r.job"
              :side="r.side"
              :star-name="r.name"
              :self="r.self"
              :auto="r.auto"
              @amount="exact = !exact"
            />
          </td>
          <td :class="[TD, NUM, COL.share]" :style="widths.share" data-col="share">{{ r.share }}</td>
          <td :class="[TD, NUM, COL.dps, 'cursor-pointer']" :style="widths.dps" data-col="dps" :title="r.dpsTitle" @click.stop="exact = !exact">{{ r.dps }}</td>
          <td :class="[TD, NUM, COL.hits]" :style="widths.hits" data-col="hits">{{ r.hits }}</td>
          <td :class="[TD, NUM, COL.crit]" :style="widths.crit" data-col="crit">{{ r.crit }}</td>
          <td :class="[TD, NUM, COL.max]" :style="widths.max" data-col="max">{{ r.max }}</td>
        </tr>
      </tbody>
    </table>
    <p v-if="!rows.length" class="empty">{{ t('meter.waitingData') }}</p>
  </div>
</template>