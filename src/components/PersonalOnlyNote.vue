<script setup lang="ts">
import { t } from '@/lib/i18n'
// A fight where the game hid a target's hit points: others' damage on it can't be known, so the numbers are our
// own only (MeterView.personalOnly).
</script>

<template>
  <p role="status" data-testid="personal-only" class="bg-warn/10" flex items-start gap-1 px-1.5 py-1 rounded-md text-warn text-xs>
    <span aria-hidden="true" shrink-0>⚠</span><span>{{ t('偵測到無法解析的資料，僅提供個人戰鬥數據') }}</span>
  </p>
</template>
