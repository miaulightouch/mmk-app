<script setup lang="ts">
import { computed, onMounted, ref, useTemplateRef } from 'vue'
import { useRoute } from 'vue-router'
import HistoryDialog from '@/components/HistoryDialog.vue'
import NotifyToasts from '@/components/NotifyToasts.vue'
import ReplayBar from '@/components/ReplayBar.vue'
import SideNav from '@/components/SideNav.vue'
import TopBar from '@/components/TopBar.vue'
import StatusBar from '@/components/StatusBar.vue'
import ScanDialog from '@/components/ScanDialog.vue'
import WebAccessDialog from '@/components/WebAccessDialog.vue'
import Modal from '@/components/ui/Modal.vue'
import { askAwake, wake } from '@/lib/awake'
import { t } from '@/lib/i18n'
import { inTauri } from '@/lib/backend'
import { connect } from '@/lib/events'
import { adopt, KeyRejected } from '@/lib/scanLink'
import { useZoom } from '@/lib/zoom'
import { useAppStore } from '@/stores/app'
import { useUpdateStore } from '@/stores/update'
import { report } from '@/lib/report'

const web = useTemplateRef('web')
const history = useTemplateRef('history')
const app = useAppStore()
const route = useRoute()
const update = useUpdateStore()
// Ctrl + − 0 work with the menu closed too.
useZoom()
/** Opened without a working access key (a home-screen app starts with none): scan the host's QR code for one. */
const scanning = ref(false)
/** The keep-awake question waits while the scanner is up: two dialogs stacked, neither can be tapped. */
const askingAwake = computed({
  get: () => askAwake.value && !scanning.value,
  set: (v: boolean) => (askAwake.value = v),
})

onMounted(async () => {
  // In the app only: other devices just view it. The app looks for updates itself; this reads what it found.
  if (inTauri) void update.follow().catch(report('update.follow'))
  try {
    await connect()
  } catch (e) {
    app.status = { state: 'error', error: e instanceof Error ? e.message : String(e) }
    if (e instanceof KeyRejected) scanning.value = true
  }
})
</script>

<template>
  <TopBar @history="history?.open()" />
  <div class="body">
    <SideNav @web="web?.open()" />
    <RouterView />
  </div>
  <!-- Pages about fights only. -->
  <ReplayBar v-if="route.meta.combat" />
  <StatusBar />
  <WebAccessDialog ref="web" />
  <ScanDialog v-model:open="scanning" @scanned="adopt" />
  <HistoryDialog ref="history" />
  <NotifyToasts />
  <!-- Opened from another device: the screen stays on only from a tap (src/lib/awake.ts). -->
  <Modal v-model:open="askingAwake" narrow :title="t('app.resumeKeepAwake')" :description="t('app.tapOkKeepScreen')">
    <p text-sm text-muted>{{ t('app.tapOkKeepScreen') }}</p>
    <template #actions>
      <button type="button" class="btn" border-accent @click="wake()">{{ t('common.ok') }}</button>
    </template>
  </Modal>
</template>
