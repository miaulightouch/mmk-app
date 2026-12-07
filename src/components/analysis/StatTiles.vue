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
    { label: 'DPS', text: compact(s.dps), full: fmt(s.dps), sub: props.one ? t('第 {rank}／{of} 名', { rank: s.rank, of: s.of }) : t('{team}合計', { team: props.team ?? t('{n} 人', { n: s.of }) }), accent: true, color: props.one ? props.color : undefined },
    { label: t('總傷害'), text: compact(s.dmg), full: fmt(s.dmg), sub: props.one ? t('佔全隊 {pct}', { pct: pct(s.share) }) : fmt(s.dmg) },
    // Strike (強擊) and combo (連擊) shares are known for the whole fight only: with a range picked, the hit count.
    {
      label: t('爆擊率'),
      text: s.hits ? pct(s.crit) : '—',
      sub: s.powerful !== null && s.rapid !== null ? t('強擊 {a}・連擊 {b}', { a: pct(s.powerful), b: pct(s.rapid) }) : t('命中 {n}', { n: fmt(s.hits) }),
      note: t('命中 {n}。強擊率、連擊率是帶該旗標的命中佔玩家本人命中的比例（召喚物與NPC不算），只算整場，選了範圍時不顯示', { n: fmt(s.hits) }),
    },
    s.maxHit === null
      ? { label: t('最高一擊'), text: '—', sub: t('只算整場'), note: t('只有整場的數字，選了範圍時不顯示') }
      : { label: t('最高一擊'), text: compact(s.maxHit), full: fmt(s.maxHit), sub: s.maxSkill || '—', note: s.maxWho || undefined },
    s.best
      ? { label: t('最強{n}秒', { n: BEST_SECS }), text: compact(s.best.dps), full: `${fmt(s.best.dps)}/s`, sub: t('{time} 起・每秒', { time: dur(s.best.from) }) }
      : { label: t('最強{n}秒', { n: BEST_SECS }), text: '—', sub: t('沒有傷害') },
    {
      label: t('沒打到'),
      text: dur(s.gapSecs),
      sub: s.gaps.length ? t('{n} 段・{pct}', { n: s.gaps.length, pct: pct(s.gapShare) }) : t('沒有空檔'),
      note: t('連續 {n} 秒以上沒有造成傷害的時間', { n: GAP_SECS }),
      bad: s.gapShare >= 0.2,
    },
  ]
})
</script>

<template>
  <StatCards :cards="cards" />
</template>
