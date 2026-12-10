<script setup lang="ts">
// One hit's damage as a receipt: the base (attack × the skill's coefficient × its enhancement), a line per kind of
// bonus with the effects behind it (their skill and stacks), what the game's flags add, the forecast, then the
// target's own factor and what is left (within the game's own roll, the tables' variance). Lines worked out from the data only are marked 推論.
// Each line starts with its icon where the game has one: the skill's on the base, an effect's (a rune's own for
// what a rune puts on) on its source; a source with none keeps the room so the column stays straight.
import { computed, ref } from 'vue'
import IconOrSlot from '@/components/IconOrSlot.vue'
import { compact, fmt } from '@/lib/format'
import { STEP_NAME, STEP_NOTE, gapText, multiplies, pct, rollPct, times, triggerName, withinRoll, type HitCalc } from '@/lib/hitCalc'
import { useNamesStore } from '@/stores/names'
import { t } from '@/lib/i18n'
import type { CalcSource } from '@/types'

const props = defineProps<{
  calc: HitCalc
  amount: number
  /** Taken by a shield instead (the receipt adds up to both). */
  absorbed: number
  target: string
  /** The hit's skill (its icon on the base line); none: no icon there. */
  skill?: number
}>()
const names = useNamesStore()
/** Each line's sources listed, or only the line (a phone has little room). */
const open = ref(true)
const rest = computed(() => props.calc.rest)
/** Within the game's own roll: the receipt adds up. */
const fits = computed(() => withinRoll(props.calc, props.amount + props.absorbed))
/** An effect's name; one the game gives none (a skill's season module) by what it is. */
const sourceName = (kind: string, key: number) => (!key ? '—' : names.names.buffs[key] || (kind === 'skillBonus' ? t('analysis.skillModule') : names.buffName(key)))
/** The skill behind a source, unless it bears the effect's own name (no need to say it twice). */
const triggerOf = (kind: string, x: CalcSource) => triggerName(sourceName(kind, x.key), x.skill !== null ? names.skillName(x.skill) : null)
/** Lower defence helps; anything else helps when it adds. */
const helps = (kind: string, v: number) => (kind === 'defence' ? v < 0 : v >= 0)
const num = (x: number) => (x >= 1e5 ? compact(x) : fmt(Math.round(x)))
const skillIcon = computed(() => (props.skill != null ? names.skillIcon(props.skill) : undefined))
/** A source's icon: its effect's; one with no effect (a skill's module), the skill's. */
const sourceIcon = (x: CalcSource) => (x.key ? names.effectIcon(x.key) : x.skill !== null ? names.skillIcon(x.skill) : undefined)
/** Whether any source has an icon: only then do the sources keep a column for them. */
const iconColumn = computed(() => props.calc.steps.some((s) => s.sources.some((x) => sourceIcon(x))))
</script>

<template>
  <section rounded-lg border border-line px-2 py-1.5 flex flex-col gap-1 font-mono>
    <h3 flex items-baseline gap-2 font-sans>
      <b text-strong>{{ t('analysis.damageBreakdown') }}</b>
      <span text-muted>{{ t('analysis.baseTimesBonuses') }}</span>
      <span flex-1></span>
      <button type="button" class="btn-ghost" text-xs @click="open = !open">{{ open ? t('analysis.hideSources') : t('analysis.showSources') }}</button>
    </h3>
    <ol flex flex-col gap-0.5>
      <li flex flex-wrap items-baseline gap-x-2>
        <span w-24 shrink-0 font-sans text-text>
          <IconOrSlot :src="skillIcon" data-icon="skill" inline-block size-4 mr-1 align-text-bottom rounded-full><i v-if="skillIcon" inline-block size-4 mr-1></i></IconOrSlot>{{ t('analysis.baseDamage') }}
        </span>
        <b text-strong>{{ num(calc.base) }}</b>
        <span text-muted text-xs>= {{ t('analysis.attack') }} {{ fmt(Math.round(calc.attack)) }}{{ t('common.multiply') }}{{ t('analysis.coef') }} {{ +calc.coef.toFixed(3) }}<template v-if="calc.enhance !== 1">{{ t('common.multiply') }}{{ t('analysis.enhance') }} {{ +calc.enhance.toFixed(3) }}</template></span>
      </li>
      <li v-for="(s, i) in calc.steps" :key="i" flex flex-col>
        <p flex flex-wrap items-baseline gap-x-2>
          <span w-24 shrink-0 font-sans text-text>{{ STEP_NAME[s.kind] ? t(STEP_NAME[s.kind]) : s.kind }}</span>
          <b text-strong>{{ times(s.factor) }}</b>
          <span v-if="s.inferred" font-sans text-xs rounded px-1 bg-raised text-muted>{{ t('analysis.inferred') }}</span>
          <span v-if="STEP_NOTE[s.kind] && s.sources.length > 1" font-sans text-xs text-muted>{{ t(STEP_NOTE[s.kind]!) }}</span>
          <span v-if="s.kind === 'defence' && calc.defence !== null" font-sans text-xs text-muted>{{ t('analysis.targetDefenceValue', { n: fmt(calc.defence) }) }}</span>
        </p>
        <ul v-if="open && s.sources.length" flex flex-col pl-26 class="max-sm:pl-4" text-xs>
          <li v-for="(x, j) in s.sources" :key="j" flex items-baseline gap-1.5 min-w-0>
            <!-- min-w: Safari leaves an image out of the line's width otherwise. -->
            <IconOrSlot v-if="names.iconShown(sourceIcon(x))" data-icon="source" shrink-0 size-4 min-w-4 self-center object-contain :src="sourceIcon(x)" />
            <i v-else-if="iconColumn" data-icon="none" shrink-0 size-4 min-w-4 self-center></i>
            <span shrink-0 :class="helps(s.kind, x.value) ? 'text-good' : 'text-bad'">{{ multiplies(s.kind) ? times(1 + x.value) : pct(x.value) }}</span>
            <span font-sans min-w-0 truncate text-text>{{ sourceName(s.kind, x.key) }}</span>
            <span v-if="x.stacks > 1" shrink-0 text-muted>{{ t('analysis.stacksN', { n: x.stacks }) }}</span>
            <span v-if="triggerOf(s.kind, x)" font-sans shrink-0 text-muted truncate>← {{ triggerOf(s.kind, x) }}</span>
            <span v-if="x.onTarget" font-sans shrink-0 text-muted>{{ t('analysis.onTargetParen') }}</span>
          </li>
        </ul>
      </li>
      <li flex items-baseline gap-x-2 border-t border-line pt-0.5>
        <span w-24 shrink-0 font-sans text-muted>{{ t('analysis.calculated') }}</span>
        <b text-text>{{ num(calc.predicted) }}</b>
      </li>
      <li v-if="calc.target !== null" flex flex-wrap items-baseline gap-x-2>
        <span w-24 shrink-0 font-sans text-text>{{ t('analysis.targetFactor') }}</span>
        <b text-strong>{{ times(calc.target) }}</b>
        <span font-sans text-xs rounded px-1 bg-raised text-muted>{{ t('analysis.inferred') }}</span>
        <span v-if="calc.defence !== null" font-sans text-xs text-muted>{{ t('analysis.sharedByHits') }}</span>
        <span v-else font-sans text-xs text-muted>{{ t('analysis.derivedFromOthers', { target }) }}</span>
      </li>
      <li flex flex-wrap items-baseline gap-x-2>
        <span w-24 shrink-0 font-sans text-text>{{ t('analysis.randomRollError') }}</span>
        <b :class="fits ? 'text-strong' : 'text-accent'">{{ times(rest) }}</b>
        <span font-sans text-xs text-muted>{{ t(fits ? 'analysis.rollNote' : 'analysis.beyondRoll', { n: rollPct(calc.variance) }) }}</span>
      </li>
      <li flex flex-wrap items-baseline gap-x-2 border-t border-line pt-0.5>
        <span w-24 shrink-0 font-sans text-strong>{{ t('analysis.actual') }}</span>
        <b text-strong text-sm>{{ fmt(amount + absorbed) }}</b>
        <span v-if="absorbed" font-sans text-xs text-muted>{{ t('analysis.shieldSplit', { a: fmt(absorbed), b: fmt(amount) }) }}</span>
      </li>
    </ol>
    <ul v-if="calc.missing.length" font-sans text-xs text-muted flex flex-col>
      <li v-for="(m, i) in calc.missing" :key="i">{{ t('analysis.unresolved', { m: gapText(m) }) }}</li>
    </ul>
  </section>
</template>
