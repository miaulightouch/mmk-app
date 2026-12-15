<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue'
import { RouterView, useRouter } from 'vue-router'
import { runAuto } from './core/stress'
import { useCoreStore } from './stores/core'

// The core subscription lives as long as the app, not as long as a page.
const core = useCoreStore()
const router = useRouter()
onMounted(() => {
  void core.init()
  // Runs only if the launcher asked for a stress test.
  void runAuto(core, () => router.push('/diagnostics'))
})
onUnmounted(() => core.dispose())
</script>

<template>
  <RouterView />
</template>
