<script setup lang="ts">
// The fight in eight numbers, for our whole side or our own character (drawn by StatCards, as the fight
// analysis's six): the totals in one row, and under it the rates of the hit kinds (暴擊, 強擊, 連擊, 追擊).
import { computed } from 'vue'
import { t } from '@/lib/i18n'
import { compact, dur, fmt, pct } from '@/lib/format'
import type { ActorView } from '@/types'
import { useMeterStore } from '@/stores/meter'
import { usePrefsStore } from '@/stores/prefs'
import StatCards, { type StatCard } from './StatCards.vue'

const meter = useMeterStore()
const prefs = usePrefsStore()

const cards = computed(() => {
  const v = meter.view
  // Our whole side, or our own character.
  const me = prefs.personal ? meter.me : null
  const s = prefs.personal ? me : v
  const has = !!v && v.hits > 0 && !!s && s.hits > 0
  let max = 0
  if (has) for (const a of me ? [me] : v.actors) max = Math.max(max, a.maxHit)
  // Strong (強擊), rapid (連擊) and double (追擊) hits as shares of players' own hits (pets and NPCs carry no such flags).
  const rated = (me ? [me] : (v?.actors ?? [])).filter((a) => a.kind === 'self' || a.kind === 'player')
  const ratedHits = rated.reduce((n, a) => n + a.hits, 0)
  const rate = (f: (a: ActorView) => number) => (has && ratedHits ? pct(rated.reduce((n, a) => n + f(a), 0) / ratedHits) : '—')
  const big = (n: number) => (has ? { text: compact(n), full: fmt(n) } : { text: '—' })
  return {
    totals: [
      { label: t('common.totalDamage'), ...big(s?.total ?? 0) },
      { label: t('common.topHit'), ...big(max) },
      { label: t('meter.fightTime'), text: has ? dur(v.duration) : '—' },
      { label: 'DPS', ...big(s?.dps ?? 0), accent: true, spark: 'dps' },
    ] as StatCard[],
    rates: [
      { label: t('common.critRate'), text: has ? pct(s.crits / s.hits) : '—', spark: 'crit' },
      { label: t('meter.strongRate'), text: rate((a) => a.powerful ?? 0) },
      { label: t('meter.rapidRate'), text: rate((a) => a.rapid ?? 0) },
      { label: t('meter.doubleRate'), text: rate((a) => a.double ?? 0) },
    ] as StatCard[],
  }
})

</script>

<template>
  <div class="grid gap-2 max-sm:gap-1">
    <StatCards :cards="cards.totals" />
    <StatCards :cards="cards.rates" />
  </div>
</template>
