<script setup lang="ts" generic="T">
// A drop-down list where several options can be on at once (Reka UI DropdownMenu with check items), styled like
// Select. The list stays open while options are picked. An option may be offered but not available yet (`disabled`,
// with a `note` beside it, such as 尚未提供). With none picked, the field says `none`.
import { DropdownMenuCheckboxItem, DropdownMenuContent, DropdownMenuItemIndicator, DropdownMenuPortal, DropdownMenuRoot, DropdownMenuTrigger } from 'reka-ui'
import Icon from '@/components/Icon.vue'

defineOptions({ inheritAttrs: false })
const model = defineModel<T[]>({ required: true })
const props = defineProps<{
  options: readonly { value: T; text: string; disabled?: boolean; note?: string }[]
  /** Shown when none is picked. */
  none: string
  label?: string
  disabled?: boolean
}>()

const on = (v: T) => model.value.includes(v)
function set(v: T, yes: boolean) {
  // In the options' order, each once.
  model.value = props.options.map((o) => o.value).filter((x) => (x === v ? yes : on(x)))
}
const shown = () =>
  props.options
    .filter((o) => on(o.value))
    .map((o) => o.text)
    .join('、') || props.none
</script>

<template>
  <DropdownMenuRoot :modal="false">
    <DropdownMenuTrigger
      v-bind="$attrs"
      :aria-label="label"
      :disabled="disabled"
      class="field group flex items-center justify-between gap-2 text-left cursor-pointer"
    >
      <span truncate :class="{ 'text-muted': !model.length }">{{ shown() }}</span>
      <Icon name="chevron" :size="12" text-muted shrink-0 transition-transform class="group-data-[state=open]:rotate-180" />
    </DropdownMenuTrigger>
    <DropdownMenuPortal>
      <DropdownMenuContent
        :side-offset="4"
        :collision-padding="8"
        align="end"
        class="pop"
        z-50 w-max overflow-hidden shadow-xl shadow-black p-1
        style="min-width: var(--reka-dropdown-menu-trigger-width); max-width: var(--reka-dropdown-menu-content-available-width)"
      >
        <DropdownMenuCheckboxItem
          v-for="(o, i) in options"
          :key="i"
          :model-value="on(o.value)"
          :disabled="o.disabled"
          flex items-center gap-2 rounded-md px-2 py-1 pr-6 relative cursor-pointer outline-none text-text
          class="data-[highlighted]:bg-raised data-[state=checked]:text-accent data-[disabled]:cursor-default data-[disabled]:text-muted"
          @update:model-value="(v: boolean | 'indeterminate') => set(o.value, v === true)"
          @select="(e: Event) => e.preventDefault()"
        >
          <span min-w-0 truncate>{{ o.text }}</span>
          <span v-if="o.note" text-xs text-muted shrink-0>{{ o.note }}</span>
          <DropdownMenuItemIndicator absolute right-1.5><Icon name="check" :size="12" /></DropdownMenuItemIndicator>
        </DropdownMenuCheckboxItem>
      </DropdownMenuContent>
    </DropdownMenuPortal>
  </DropdownMenuRoot>
</template>
