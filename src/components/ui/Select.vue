<script setup lang="ts" generic="T">
// A drop-down list (Reka UI Select), styled like the text fields. Options carry any value; the list
// works on their positions, as Reka gives the empty string a meaning of its own. The open list is as wide as
// its longest option (at least the field), up to the window less a margin; past that, an option is cut short with ….
import { computed } from 'vue'
import { SelectContent, SelectItem, SelectItemIndicator, SelectItemText, SelectPortal, SelectRoot, SelectScrollDownButton, SelectScrollUpButton, SelectTrigger, SelectValue, SelectViewport } from 'reka-ui'
import Icon, { type GlyphName } from '@/components/Icon.vue'

defineOptions({ inheritAttrs: false })
const model = defineModel<T>({ required: true })
const props = defineProps<{
  options: readonly { value: T; text: string }[]
  label?: string
  title?: string
  disabled?: boolean
  /** Numbers in the number font (the fight list). */
  mono?: boolean
  /** Larger options, easy to pick with a finger (the replay bar). */
  large?: boolean
  /** Only this icon is shown, in place of the value (a narrow menu); the caller styles the button. */
  icon?: GlyphName
}>()

const index = computed({
  get: () => {
    const i = props.options.findIndex((o) => o.value === model.value)
    return i < 0 ? undefined : String(i)
  },
  set: (i) => {
    const o = i === undefined ? undefined : props.options[Number(i)]
    if (o) model.value = o.value
  },
})

const SCROLL = 'flex items-center justify-center h-5 text-muted cursor-default'
</script>

<template>
  <SelectRoot v-model="index" :disabled="disabled">
    <SelectTrigger
      v-bind="$attrs"
      :aria-label="label"
      :title="title"
      :class="icon ? 'cursor-pointer' : { 'field group flex items-center justify-between gap-2 text-left cursor-pointer': true, 'font-mono text-xs': mono }"
    >
      <Icon v-if="icon" :name="icon" :size="20" />
      <!-- Its text from the options as they are now: an option keeps its position while its text changes. -->
      <SelectValue v-if="!icon" truncate>{{ index === undefined ? '—' : options[Number(index)]!.text }}</SelectValue>
      <Icon v-if="!icon" name="chevron" :size="12" text-muted shrink-0 transition-transform class="group-data-[state=open]:rotate-180" />
    </SelectTrigger>
    <SelectPortal>
      <SelectContent
        position="popper"
        :side-offset="4"
        :collision-padding="8"
        class="pop"
        z-50 w-max overflow-hidden shadow-xl shadow-black
        :class="{ 'font-mono': mono }"
        style="min-width: var(--reka-select-trigger-width); max-width: var(--reka-select-content-available-width); max-height: min(20rem, var(--reka-select-content-available-height))"
      >
        <!-- Shown only while there is more that way: a list cut off near an option's edge doesn't look like it scrolls. -->
        <SelectScrollUpButton :class="SCROLL"><Icon name="chevron" :size="12" rotate-180 /></SelectScrollUpButton>
        <SelectViewport p-1>
          <SelectItem
            v-for="(o, i) in options"
            :key="i"
            :value="String(i)"
            flex items-center gap-2 rounded-md px-2 py-1 pr-6 relative cursor-pointer outline-none text-text
            class="data-[highlighted]:bg-raised data-[state=checked]:text-accent"
            :class="{ 'min-h-9 text-base pointer-coarse:min-h-11 pr-8': large }"
          >
            <SelectItemText min-w-0 truncate>{{ o.text }}</SelectItemText>
            <SelectItemIndicator absolute right-1.5><Icon name="check" :size="12" /></SelectItemIndicator>
          </SelectItem>
        </SelectViewport>
        <SelectScrollDownButton :class="SCROLL"><Icon name="chevron" :size="12" /></SelectScrollDownButton>
      </SelectContent>
    </SelectPortal>
  </SelectRoot>
</template>
