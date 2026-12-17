<script setup lang="ts">
import { onMounted, onUnmounted, watch } from 'vue'
import { RouterView, useRouter } from 'vue-router'
import { runAuto } from './core/stress'
import { useCoreStore } from './stores/core'

// The core subscription lives as long as the app, not as long as a page.
const core = useCoreStore()
const router = useRouter()
watch(() => core.mode, mode => {
  if (mode === 'stress') void runAuto(core, () => router.push('/diagnostics'))
})
onMounted(() => void core.init())
onUnmounted(() => core.dispose())
</script>

<template>
  <RouterView />
</template>
