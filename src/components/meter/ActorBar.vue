<script setup lang="ts">
// One actor's damage bar, as the meter's ranking draws it and the fight analysis's list too: the job's icon (a
// pet's or companion's mark), the star that marks a character as our own, the name and, at the right end, the
// damage, all on a bar as long as the damage. Either the bar or the name carries the actor's color, never both:
// the bar when it reaches past the name, otherwise the name. A name too long for its row is cut short with …,
// whole in its tooltip. 20 px high, so a row with it is as high as the skill table's.
import { useResizeObserver } from '@vueuse/core'
import { ref, useTemplateRef, watch } from 'vue'
import IconOrSlot from '@/components/IconOrSlot.vue'
import Icon from '@/components/Icon.vue'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import { t } from '@/lib/i18n'

const props = defineProps<{
  label: string
  color: string
  /** The bar's length, e.g. "42.5%". */
  width: string
  amount: string
  amountTitle?: string
  jobIcon?: string
  job?: string
  side?: 'pet' | 'companion' | null
  /** The character's own name, for the star; none: no star. */
  starName?: string | null
  self?: boolean
  /** Our own character as the game says: its star cannot be taken off. */
  auto?: boolean
}>()
/** The damage tapped (to show it in full). */
const emit = defineEmits<{ amount: [] }>()
const names = useNamesStore()
const prefs = usePrefsStore()

const fill = useTemplateRef('fill')
const who = useTemplateRef('who')
const covered = ref(false)
let frame = 0
function measure() {
  frame = 0
  const f = fill.value,
    w = who.value
  covered.value = !!f && !!w && f.offsetWidth >= w.offsetLeft + w.offsetWidth
}
const schedule = () => (frame ||= requestAnimationFrame(measure))
watch(() => [props.width, props.label, props.amount], schedule, { flush: 'post', immediate: true })
useResizeObserver(fill, schedule)
useResizeObserver(who, schedule)
</script>

<script lang="ts">
// The cells of the rows' tables (the meter's ranking, the fight analysis's list), so both draw theirs alike: 1 unit
// of padding a side, rows 25 px with the 20 px bar; numbers never cut short (their columns are as wide as they are,
// lib/columns.ts).
export const RANK_TH = 'font-medium px-1 py-1 short:py-0.5 border-b border-line'
export const RANK_TD = 'px-1 py-0.5 border-b border-line/60 whitespace-nowrap'
</script>

<template>
  <div relative flex items-center justify-between h-5 rounded bg-raised :title="amountTitle">
    <i ref="fill" absolute inset-y-0 left-0 rounded class="bg-white/10" :style="covered ? { width, background: color, opacity: 0.5 } : { width }"></i>
    <span ref="who" relative flex items-center gap-0.5 min-w-0 pl-1 whitespace-nowrap text-sm text-strong text-shadow-sm :class="{ 'font-semibold': self }">
      <IconOrSlot v-if="names.iconShown(jobIcon)" shrink-0 size-5 min-w-5 :src="jobIcon" :alt="job" :title="job" />
      <Icon v-else-if="side === 'pet'" shrink-0 p-px text-chip name="pet" :size="18" :label="t('common.pet')" />
      <Icon v-else-if="side === 'companion'" shrink-0 p-px text-chip name="companion" :size="18" :label="t('common.npc')" />
      <i v-else-if="names.iconsReady" shrink-0 size-5 min-w-5></i>
      <button
        v-if="starName"
        type="button"
        relative grid place-items-center px-0.5 leading-none cursor-pointer
        :class="self ? 'text-self' : 'text-faint hover:text-self'"
        class="disabled:cursor-default after:(content-empty absolute -inset-x-1 -inset-y-1.5)"
        :disabled="auto"
        :title="auto ? t('meter.autoSelf') : t('meter.markSelf')"
        :aria-label="auto ? t('meter.autoSelf') : t('meter.markSelf')"
        @click.stop="prefs.toggleSelf(starName)"
      >
        <!-- Looks as small as it is; a finger may hit anywhere in the row's height and a little to each side. -->
        <Icon name="star" :size="13" />
      </button>
      <span min-w-0 truncate :title="label" :style="covered ? undefined : { color }">{{ label }}</span>
      <span v-if="job && !jobIcon && !side" shrink-0 px-1 rounded text-xs font-normal text-chip class="bg-black/30">{{ job }}</span>
      <slot />
    </span>
    <span relative shrink-0 px-1 font-mono text-xs text-strong text-shadow-sm cursor-pointer @click.stop="emit('amount')">{{ amount }}</span>
  </div>
</template>
