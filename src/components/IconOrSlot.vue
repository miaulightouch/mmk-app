<script setup lang="ts">
// An icon the app serves (`iconUrl`), or what the slot holds where there is none or it does not load. One that fails is
// kept as failed for the whole app for a while (the names store), so it is not asked for again on another tile or page.
import { useNamesStore } from '@/stores/names'

defineOptions({ inheritAttrs: false })
defineProps<{ src: string | null | undefined }>()
const names = useNamesStore()
</script>

<template>
  <img
    v-if="names.iconShown(src)"
    alt=""
    v-bind="$attrs"
    :src="src"
    @load="names.iconLoaded(src)"
    @error="names.iconBroken(src)"
  />
  <slot v-else />
</template>
