<script setup lang="ts">
// An on/off setting (Reka UI Switch): grey when off. A choice between two modes is <LabelSwitch> instead.
import { SwitchRoot, SwitchThumb } from 'reka-ui'

// A setting left unset reads as off.
const on = defineModel<boolean | undefined>({ required: true })
defineProps<{ label?: string; disabled?: boolean; id?: string }>()
</script>

<template>
  <SwitchRoot
    :id="id"
    v-model="on"
    :aria-label="label"
    :disabled="disabled"
    relative inline-flex shrink-0 w-9 h-5 p-0.5 rounded-full bg-line-strong cursor-pointer transition-colors
    class="aria-checked:bg-accent focus-visible:(outline-2 outline-offset-2 outline-accent/60) disabled:(opacity-50 cursor-default)"
  >
    <SwitchThumb block size-4 rounded-full bg-text transition-transform class="data-[state=checked]:(translate-x-4 bg-on-accent)" />
  </SwitchRoot>
</template>
