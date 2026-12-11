<script setup lang="ts">
import { computed } from 'vue'
import IconOrSlot from '@/components/IconOrSlot.vue'
import { vFit } from '@/lib/fit'
import { t } from '@/lib/i18n'
import { useNamesStore } from '@/stores/names'

// One tile of the progress page, laid out like the game's life skill grid: a framed tile with a ring for how far
// it is, the count (or a picture) inside it and the name under it. Taken rewards grey out, keeping their count;
// one that can be taken shows green; one not started yet can be tinted. A name too long for one line shrinks, its line keeping its height. Tiles of a grid are as tall as the tallest (the grid's rows stretch them).
const props = defineProps<{
  title: string
  count: number
  goal: number
  /** Its reward was taken (or nothing is left to take). */
  rewarded?: boolean
  /** Needs a membership: its name, shown as an M at the tile's top left corner. */
  membership?: string
  /** It needs a membership the account lacks. */
  locked?: boolean
  /** A picture inside the ring; the count (or the label) then goes on a line under the name. */
  image?: string
  /** Where the picture is cropped to (CSS object-position), or `glyph`: a small icon, whole, in the middle. */
  imagePos?: string
  /** In place of the count: under the name with a picture, else inside the ring. */
  label?: string
  /** A line under the name, in small muted letters (who gives a job). */
  sub?: string
  /** The ring's and the label's color, in place of the usual ones. */
  color?: string
  /** Not started yet: tinted in the accent color, as a reminder. */
  warn?: boolean
  /** Shown on hover. */
  hint?: string
  /** One line instead of a tile, for a card too small for the rings: the picture (if any) first, then the name
   * (and the line under it, muted, after it) and the count, with a bar along the bottom edge for how far it is. */
  compact?: boolean
}>()

const names = useNamesStore()
/** The picture, unless it did not load (`IconOrSlot`): then the tile is laid out as one without. */
const shown = computed(() => (names.iconShown(props.image) ? props.image : undefined))

const R = 23
const C = 2 * Math.PI * R
const done = () => props.goal > 0 && props.count >= props.goal
const filled = () => (props.goal > 0 ? Math.min(1, props.count / props.goal) : 0)
const bar = () => (props.color ? '' : props.rewarded ? 'bg-muted' : done() ? 'bg-good' : 'bg-accent')
const ring = () => (props.color ? '' : props.rewarded ? 'stroke-muted' : done() ? 'stroke-good' : 'stroke-accent')
</script>

<template>
  <li
    v-if="compact"
    relative
    min-w-0
    flex
    items-center
    gap-1.5
    px-1.5
    py-0.75
    rounded
    border
    overflow-hidden
    :class="warn ? 'border-accent/50 bg-accent/8' : 'border-line'"
    :data-locked="locked || undefined"
    :data-rewarded="rewarded || undefined"
    data-compact
    :title="locked ? t('progress.noMembership', { name: membership ?? '' }) : hint || undefined"
  >
    <span
      v-if="membership"
      data-membership
      shrink-0
      size-4
      grid
      place-items-center
      rounded-sm
      bg-accent
      text-on-accent
      text-xs
      font-bold
      leading-none
      :class="locked ? 'opacity-40' : ''"
      :title="t('progress.needsItem', { name: membership })"
      >M</span
    >
    <div flex-1 min-w-0 flex items-center gap-1.5 :class="locked || rewarded ? 'opacity-40' : ''">
      <IconOrSlot
        v-if="shown"
        :src="shown"
        shrink-0
        size-5
        rounded-full
        :class="imagePos === 'glyph' ? 'object-contain opacity-80' : 'object-cover'"
        :style="imagePos && imagePos !== 'glyph' ? { objectPosition: imagePos } : undefined"
      />
      <span v-fit flex-1 min-w-0 block text-xs leading-5 whitespace-nowrap overflow-hidden
        >{{ title }}<span v-if="sub" ml-1.5 text-muted data-sub>{{ sub }}</span></span
      >
      <span
        shrink-0
        text-xs
        leading-5
        font-semibold
        tabular-nums
        whitespace-nowrap
        data-count
        :class="!color && !rewarded && done() ? 'text-good' : ''"
        :style="color ? { color } : undefined"
        >{{ label ?? `${count}/${goal}` }}</span
      >
    </div>
    <span absolute inset-x-0 bottom-0 h-0.75 bg-raised :class="locked || rewarded ? 'opacity-40' : ''">
      <span
        block
        h-full
        :class="bar()"
        :style="{ width: `${filled() * 100}%`, ...(color ? { background: color } : {}) }"
      />
    </span>
  </li>
  <li
    v-else
    relative
    h-full
    min-w-0
    flex
    flex-col
    items-center
    justify-center
    gap-1
    px-1
    pt-2
    pb-1.5
    rounded-lg
    border
    text-center
    :class="warn ? 'border-accent/50 bg-accent/8' : 'border-line'"
    :data-locked="locked || undefined"
    :data-rewarded="rewarded || undefined"
    :title="locked ? t('progress.noMembership', { name: membership ?? '' }) : hint || undefined"
  >
    <span
      v-if="membership"
      data-membership
      class="absolute left-1 top-1"
      size-4
      grid
      place-items-center
      rounded-sm
      bg-accent
      text-on-accent
      text-xs
      font-bold
      leading-none
      :class="locked ? 'opacity-40' : ''"
      :title="t('progress.needsItem', { name: membership })"
      >M</span
    >
    <div w-full flex flex-col items-center gap-1 :class="locked || rewarded ? 'opacity-40' : ''">
      <div relative size-18 shrink-0>
        <div v-if="shown" absolute class="inset-[9.5%]" rounded-full overflow-hidden>
          <IconOrSlot
            :src="shown"
            size-full
            :class="imagePos === 'glyph' ? 'object-contain p-3 opacity-80' : 'object-cover'"
            :style="imagePos && imagePos !== 'glyph' ? { objectPosition: imagePos } : undefined"
          />
        </div>
        <svg viewBox="0 0 52 52" absolute inset-0 size-full class="-rotate-90">
          <circle cx="26" cy="26" :r="R" fill="none" stroke-width="3.5" class="stroke-raised" />
          <circle
            v-if="filled() > 0"
            cx="26"
            cy="26"
            :r="R"
            fill="none"
            stroke-width="3.5"
            stroke-linecap="round"
            :stroke-dasharray="`${C * filled()} ${C}`"
            :class="ring()"
            :style="color ? { stroke: color } : undefined"
          />
        </svg>
        <span
          v-if="!shown"
          absolute
          inset-0
          grid
          place-items-center
          tabular-nums
          tracking-tight
          :class="[
            !rewarded && done() ? 'text-good' : '',
            (label ?? `${count}/${goal}`).length > 5 ? 'text-sm' : 'text-base',
          ]"
          data-count
          >{{ label ?? `${count}/${goal}` }}</span
        >
      </div>
      <span v-fit class="leading-[0.9375rem]" block w-full text-xs whitespace-nowrap overflow-hidden>{{ title }}</span>
      <span
        v-if="sub"
        v-fit
        block
        w-full
        text-xs
        class="leading-[0.9375rem]"
        whitespace-nowrap
        overflow-hidden
        text-muted
        data-sub
        >{{ sub }}</span
      >
      <span
        v-if="shown"
        v-fit
        block
        w-full
        text-sm
        font-semibold
        class="leading-[1.09375rem]"
        whitespace-nowrap
        overflow-hidden
        tabular-nums
        data-count
        :class="!color && !rewarded && done() ? 'text-good' : ''"
        :style="color ? { color } : undefined"
        >{{ label ?? `${count}/${goal}` }}</span
      >
    </div>
  </li>
</template>
