<script setup lang="ts">
// A number typed in, with its unit inside the field on the right.
const value = defineModel<number>({ required: true })
defineProps<{ unit: string; min?: number; max?: number; label: string; disabled?: boolean }>()
</script>

<template>
  <span relative flex>
    <input v-model.number="value" class="field" w-20 pr-7 text-right font-mono type="number" :min="min" :max="max" :aria-label="label" :disabled="disabled" />
    <span absolute right-2 inset-y-0 flex items-center text-sm text-muted pointer-events-none>{{ unit }}</span>
  </span>
</template>
