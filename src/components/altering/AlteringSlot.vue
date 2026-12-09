<script setup lang="ts">
// One work of an altering queue, as the game draws it: a ring for how far it is with the picture of what it makes inside
// and the percent on it, then its name and the time it has left (or that it is ready to take). Only the one being made
// counts down; one waiting its turn shows how long it takes on its own, not counting the works before it.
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
    <div relative shrink-0 w-full aspect-square class="max-w-13 sm:max-w-17">
      <GameIcon kind="item" :name="work.icon" round class="absolute inset-[17.6%] !size-auto" />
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
    <span class="work-name" block w-full mt-1 text-xs leading-4 data-name>{{ name() }}</span>
    <span
      block
      w-full
      tabular-nums
      whitespace-nowrap
      class="text-[11px] sm:text-xs"
      :class="work.done ? 'text-good font-semibold' : work.making ? 'text-muted' : 'text-muted opacity-70'"
      :data-making="work.making || undefined"
      data-left
      >{{ work.done ? t('可領取') : clock(work.making ? work.left : work.duration) }}</span
    >
  </li>
</template>

<style scoped>
/* The name takes up to two lines, the characters shared evenly between them (a short one stays on one), and always two
   lines of height, so the ring, percent and time of the works in a row sit alike; more than two lines ends in an
   ellipsis. */
.work-name {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
  min-height: 2rem;
  text-wrap: balance;
  overflow-wrap: anywhere;
}
</style>
