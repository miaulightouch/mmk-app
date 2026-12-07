<script setup lang="ts">
// A switch between two modes, each named inside the track (技能／目標, 全體／個人) (Reka UI Switch). Both sides
// are a choice, so both are colored: accent for the first, the self blue for the second. For turning one
// thing on or off, settings use <Toggle> instead, grey when off.
import { SwitchRoot, SwitchThumb } from 'reka-ui'
import { computed } from 'vue'

const on = defineModel<boolean>({ required: true })
const props = defineProps<{ offText: string; onText: string; label: string; title?: string }>()
/** As wide as the longer text needs (12 px type: a CJK character 1 em, others about half), at least 3.5 rem. */
const width = computed(() => {
  const em = (s: string) => [...s].reduce((n, c) => n + (c.codePointAt(0)! >= 0x2e80 ? 1 : 0.6), 0)
  return `max(3.5rem, ${(Math.max(em(props.offText), em(props.onText)) * 0.75 + 2).toFixed(2)}rem)`
})
</script>

<template>
  <SwitchRoot
    v-model="on"
    :aria-label="label"
    :title="title"
    :style="{ width, '--travel': `calc(${width} - 1.25rem)` }"
    class="group aria-checked:bg-self focus-visible:(outline-2 outline-offset-2 outline-accent/60) pointer-coarse:my-1.5"
    relative block shrink-0 h-5 rounded-full bg-accent overflow-hidden cursor-pointer transition-colors
  >
    <span
      absolute inset-y-0 left-5 right-0.5 grid place-items-center text-xs font-semibold leading-none text-on-accent transition
      class="group-aria-checked:(opacity-0 translate-x-2)"
    >{{ offText }}</span>
    <span
      absolute inset-y-0 left-0.5 right-5 grid place-items-center text-xs font-semibold leading-none text-on-self opacity-0 transition
      class="-translate-x-2 group-aria-checked:(opacity-100 translate-x-0)"
    >{{ onText }}</span>
    <SwitchThumb absolute top-0.5 left-0.5 block size-4 rounded-full bg-knob shadow transition-transform class="data-[state=checked]:translate-x-[var(--travel)]" />
  </SwitchRoot>
</template>
