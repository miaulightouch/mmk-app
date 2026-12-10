<script setup lang="ts" generic="T extends string">
// Where a notice goes, as a row of icon buttons: lit = it goes there, dim = it does not. A button is a switch
// (`aria-pressed`) named by the place; with `text` (room to spare) the place's name is beside its icon,
// else the icon alone, which the legend above the rows explains. A place offered with a `note` (nobody has it yet) can
// still be chosen; the note is in the name and the tooltip.
import Icon, { type GlyphName } from '@/components/Icon.vue'
import { t } from '@/lib/i18n'
import { toggled } from '@/lib/notify'

const model = defineModel<T[]>({ required: true })
const props = defineProps<{
  options: readonly { value: T; text: string; icon: GlyphName; note?: string }[]
  /** Names the group (what the buttons choose for). */
  label: string
  text?: boolean
  disabled?: boolean
}>()

// The place's name; `aria-pressed` says whether it is on.
const name = (o: (typeof props.options)[number]) => o.text + (o.note ? t('common.parenthetical', { text: o.note }) : '')
const flip = (v: T) => (model.value = toggled(props.options.map((o) => o.value), model.value, v))
</script>

<template>
  <div role="group" :aria-label="label" flex items-center gap-1 :class="{ 'opacity-50': disabled }">
    <button
      v-for="o in options"
      :key="o.value"
      type="button"
      :aria-pressed="model.includes(o.value)"
      :aria-label="name(o)"
      :title="name(o)"
      :disabled="disabled"
      flex items-center justify-center gap-1.5 h-8 rounded-md text-sm cursor-pointer outline-none focus-visible:ring-2 ring-accent disabled:cursor-default
      :class="[text ? 'px-2.5' : 'w-8', model.includes(o.value) ? 'bg-accent text-on-accent' : 'bg-raised text-muted hover:text-text']"
      @click="flip(o.value)"
    >
      <Icon :name="o.icon" :size="16" />
      <span v-if="text" whitespace-nowrap>{{ o.text }}</span>
    </button>
  </div>
</template>
