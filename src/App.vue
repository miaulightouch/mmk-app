<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue'
import { RouterView } from 'vue-router'
import { useCoreStore } from './stores/core'

// The core subscription lives as long as the app, not as long as a page.
const core = useCoreStore()
onMounted(() => void core.init())
onUnmounted(() => core.dispose())
</script>

<template>
  <RouterView />
</template>
