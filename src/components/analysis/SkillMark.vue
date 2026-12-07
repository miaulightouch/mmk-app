<script setup lang="ts">
// A skill's key in its player's color, or a ring for skills without one.
defineProps<{ keycap?: string; color: string }>()
</script>

<template>
  <b v-if="keycap" shrink-0 size-4 rounded text-center font-mono font-semibold leading-4 text-bg :style="{ background: color }">{{ keycap }}</b>
  <b v-else shrink-0 size-3 min-w-3 mx-0.5 rounded border-2 :style="{ borderColor: color }"></b>
</template>
