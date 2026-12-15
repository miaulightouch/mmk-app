<script setup lang="ts">
import { RouterLink } from 'vue-router'
</script>

<template>
  <main class="flex h-screen flex-col items-center justify-center gap-4">
    <p class="text-4xl font-bold">MMK</p>
    <RouterLink to="/diagnostics">核心診斷</RouterLink>
  </main>
</template>
