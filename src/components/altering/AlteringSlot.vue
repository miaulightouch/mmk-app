<script setup lang="ts">
// One work of an altering queue, as the game draws it: a ring for how far it is with the picture of what it makes inside
// and the percent on it, then its name and the time it has left (or that it is ready to take).
import GameIcon from '@/components/barter/GameIcon.vue'
import { clock, percent, type WorkRow } from '@/lib/altering'
import { t } from '@/lib/i18n'

const props = defineProps<{ work: WorkRow }>()

const R = 23
const C = 2 * Math.PI * R
const name = () => props.work.name || t('（名稱未知）')
</script>

<template>
  <li
    min-w-0
    flex
    flex-col
    items-center
    gap-0.5
    text-center
    :title="name()"
    :data-done="work.done || undefined"
    data-work
  >
    <div relative size-17 shrink-0>
      <GameIcon kind="item" :name="work.icon" :size="44" round class="absolute left-[12px] top-[12px]" />
      <svg viewBox="0 0 52 52" absolute inset-0 size-full class="-rotate-90" aria-hidden="true">
        <circle cx="26" cy="26" :r="R" fill="none" stroke-width="3.5" class="stroke-raised" />
        <circle
          v-if="work.progress > 0"
          cx="26"
          cy="26"
          :r="R"
          fill="none"
          stroke-width="3.5"
          stroke-linecap="round"
          :stroke-dasharray="`${C * work.progress} ${C}`"
          :class="work.done ? 'stroke-good' : 'stroke-accent'"
        />
      </svg>
      <span
        absolute
        inset-x-0
        class="-bottom-1.5"
        mx-auto
        w-fit
        px-1.5
        rounded-full
        text-xs
        font-semibold
        leading-4
        tabular-nums
        border
        :class="work.done ? 'bg-good text-on-accent border-good' : 'bg-panel border-line'"
        data-percent
        >{{ percent(work) }}%</span
      >
    </div>
    <span block w-full mt-1 truncate text-xs>{{ name() }}</span>
    <span
      block
      w-full
      text-xs
      tabular-nums
      whitespace-nowrap
      :class="work.done ? 'text-good font-semibold' : 'text-muted'"
      data-left
      >{{ work.done ? t('可領取') : clock(work.left) }}</span
    >
  </li>
</template>
