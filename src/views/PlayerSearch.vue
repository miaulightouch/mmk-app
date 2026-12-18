<script setup lang="ts">
import { computed } from 'vue'
import { useCoreStore } from '../stores/core'

const props = defineProps<{ label: string, modelValue: string }>()
const emit = defineEmits<{ 'update:modelValue': [value: string] }>()
const core = useCoreStore()
const session = core.playerSession
// A pending IME composition can commit while the old input is being removed.
const search = computed({
  get: () => props.modelValue,
  set(value: string) {
    if (session === core.playerSession) emit('update:modelValue', value)
  },
})
</script>

<template>
  <input v-model="search" type="search" autocomplete="off" :placeholder="label" :aria-label="label">
</template>
