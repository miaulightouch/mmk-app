<script setup lang="ts">
// Six numbers for whoever is picked, over the span in view, each with what it is compared to underneath; drawn
// as the meter's page draws its five (StatCards: one row wherever they fit whole). A tap shows all of a card.
import { computed } from 'vue'
import StatCards, { type StatCard } from '@/components/meter/StatCards.vue'
import { BEST_SECS, GAP_SECS, type Stats } from '@/lib/analysis'
import { compact, dur, fmt, pct } from '@/lib/format'
import { t } from '@/lib/i18n'

const props = defineProps<{ stats: Stats; /** One player (not our whole side). */ one: boolean; color: string; /** Who our whole side is, e.g. "19 人＋11 召喚物". */ team?: string }>()

const cards = computed<StatCard[]>(() => {
  const s = props.stats
  return [
    { label: 'DPS', text: compact(s.dps), full: fmt(s.dps), sub: props.one ? t('analysis.rankOf', { rank: s.rank, of: s.of }) : t('analysis.teamCombined', { team: props.team ?? t('common.peopleN', { n: s.of }) }), accent: true, color: props.one ? props.color : undefined },
    { label: t('common.totalDamage'), text: compact(s.dmg), full: fmt(s.dmg), sub: props.one ? t('analysis.shareOfTeam', { pct: pct(s.share) }) : fmt(s.dmg) },
    // Strong (強擊), rapid (連擊) and double (追擊) hit shares are known for the whole fight only: with a range picked, the hit count.
    {
      label: t('common.critRate'),
      text: s.hits ? pct(s.crit) : '—',
      sub: s.powerful !== null && s.rapid !== null && s.double !== null ? t('analysis.hitKindRates', { a: pct(s.powerful), b: pct(s.rapid), c: pct(s.double) }) : t('analysis.hitCount', { n: fmt(s.hits) }),
      note: t('analysis.hitRatesNote', { n: fmt(s.hits) }),
    },
    s.maxHit === null
      ? { label: t('common.topHit'), text: '—', sub: t('analysis.wholeFightOnly') }
      : { label: t('common.topHit'), text: compact(s.maxHit), full: fmt(s.maxHit), sub: s.maxSkill || '—', note: s.maxWho || undefined },
    s.best
      ? { label: t('analysis.bestWindow', { n: BEST_SECS }), text: compact(s.best.dps), full: `${fmt(s.best.dps)}/s`, sub: t('analysis.perSecond', { time: dur(s.best.from) }) }
      : { label: t('analysis.bestWindow', { n: BEST_SECS }), text: '—', sub: t('analysis.noDamage') },
    {
      label: t('analysis.idle'),
      text: dur(s.gapSecs),
      sub: s.gaps.length ? t('analysis.gapsShare', { n: s.gaps.length, pct: pct(s.gapShare) }) : t('analysis.noGaps'),
      note: t('analysis.idleExplain', { n: GAP_SECS }),
      bad: s.gapShare >= 0.2,
    },
  ]
})
</script>

<template>
  <StatCards :cards="cards" />
</template>
