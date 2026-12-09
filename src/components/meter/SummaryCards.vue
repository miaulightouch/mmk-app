<script setup lang="ts">
// The fight in five numbers, for our whole side or our own character (drawn by StatCards, as the fight
// analysis's six).
import { computed } from 'vue'
import { t } from '@/lib/i18n'
import { compact, dur, fmt, pct } from '@/lib/format'
import { useMeterStore } from '@/stores/meter'
import { usePrefsStore } from '@/stores/prefs'
import StatCards, { type StatCard } from './StatCards.vue'

const meter = useMeterStore()
const prefs = usePrefsStore()

const cards = computed<StatCard[]>(() => {
  const v = meter.view
  // Our whole side, or our own character.
  const me = prefs.personal ? meter.me : null
  const s = prefs.personal ? me : v
  const has = !!v && v.hits > 0 && !!s && s.hits > 0
  let max = 0
  if (has) for (const a of me ? [me] : v.actors) max = Math.max(max, a.maxHit)
  const big = (n: number) => (has ? { text: compact(n), full: fmt(n) } : { text: '—' })
  return [
    { label: t('common.totalDamage'), ...big(s?.total ?? 0) },
    { label: t('common.topHit'), ...big(max) },
    { label: t('meter.fightTime'), text: has ? dur(v.duration) : '—' },
    { label: t('common.critRate'), text: has ? pct(s.crits / s.hits) : '—', spark: 'crit' },
    { label: 'DPS', ...big(s?.dps ?? 0), accent: true, spark: 'dps' },
  ]
})

</script>

<template>
  <StatCards :cards="cards" />
</template>
