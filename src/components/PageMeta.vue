<script setup lang="ts">
// A page's status or meta line (when its data was last updated, how much is saved…): not a card of its own, so it
// sits in the header at the right, the same on every page (<TopBar>'s #topbar-meta). Attributes land on the text.
defineOptions({ inheritAttrs: false })
</script>

<template>
  <Teleport defer to="#topbar-meta">
    <span class="hint" whitespace-nowrap truncate min-w-0 v-bind="$attrs"><slot /></span>
  </Teleport>
</template>
