<script setup lang="ts">
// With the admin key, a viewer's settings page and the host's settings page are one switch apart: off, this device's
// own settings; on, the host's. The page changes in place (back goes where it came from before).
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import Toggle from '@/components/ui/Toggle.vue'
import { t } from '@/lib/i18n'

const route = useRoute()
const router = useRouter()
const host = computed({
  get: () => route.name === 'host-settings',
  set: (on: boolean) => void router.replace({ name: on ? 'host-settings' : 'settings' }),
})
</script>

<template>
  <label flex items-center gap-2 text-sm cursor-pointer>
    <Toggle v-model="host" :label="t('common.hostSettings')" />
    {{ t('common.hostSettings') }}
  </label>
</template>
