<script setup lang="ts">
// A time chart's tooltip: the time, targets broken, values by series, and skill uses.
import type { Tip } from '@/lib/chart/tip'
import { t } from '@/lib/i18n'

const props = defineProps<{
  tip: Tip
  /** Width of the plot (CSS px): past its middle, the tip opens to the left. */
  width: number
  /** Most skill uses listed. */
  casts?: number
  /** Room for longer names (skill｜actor). */
  wide?: boolean
}>()
const limit = () => props.casts ?? 8
</script>

<template>
  <!-- Beside the pointer; past the plot's middle, to its left. -->
  <div
    class="pop"
    absolute top-1 z-10 pointer-events-none flex flex-col gap-0.5 min-w-32 px-2 py-1 whitespace-nowrap
    :class="[tip.left > width / 2 ? '-translate-x-full -ml-3' : 'ml-3', wide ? 'max-w-sm' : 'max-w-60']"
    :style="{ left: tip.left + 'px' }"
  >
    <b font-mono font-medium text-muted>{{ tip.time }}<template v-if="tip.total">{{ t('common.space') }}{{ tip.total }}</template></b>
    <span v-for="(b, i) in tip.breaks" :key="'b' + i" text-bad font-semibold>{{ t('chart.breakTime', { b }) }}</span>
    <span v-for="(r, i) in tip.rows" :key="'r' + i" flex items-center gap-1 min-w-0
      ><i size-2 rounded-xs shrink-0 :style="{ background: r.color }"></i>{{ r.name }}<em ml-auto pl-3 not-italic font-mono>{{ r.value }}</em
      ><small v-if="r.sub" ml-2 min-w-12 text-xs text-muted font-mono>{{ r.sub }}</small></span
    >
    <span v-if="tip.more" text-muted>{{ t('chart.moreItems', { n: tip.more }) }}</span>
    <!-- Skill uses: a thin mark, as the ticks on the lane. -->
    <span v-for="(c, i) in tip.casts.slice(0, limit())" :key="'c' + i" flex items-center gap-1 min-w-0
      ><i w-1 h-3 rounded-xs shrink-0 :style="{ background: c.color }"></i><span truncate :style="{ color: c.color }">{{ c.name }}</span
      ><em v-if="c.count > 1" ml-2 not-italic font-mono text-muted>{{ t('common.times', { n: c.count }) }}</em></span
    >
    <span v-if="tip.casts.length > limit()" text-muted>{{ t('chart.moreSkills', { n: tip.casts.length - limit() }) }}</span>
  </div>
</template>