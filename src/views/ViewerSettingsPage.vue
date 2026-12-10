<script setup lang="ts">
// A viewer's settings (the remote view opened from another device): how this device shows things, kept on the
// device only. Nothing here reaches the app, whose own settings stay on the host (with the admin key, a switch
// below goes to those). Changes apply at once. In tabs like the host's settings page.
import { computed, ref } from 'vue'
import ModeSwitch from '@/components/ModeSwitch.vue'
import SettingsShell from '@/components/SettingsShell.vue'
import { useAppStore } from '@/stores/app'
import BuildRows from '@/components/BuildRows.vue'
import ScanDialog from '@/components/ScanDialog.vue'
import MoneyChoices from '@/components/MoneyChoices.vue'
import SettingRow from '@/components/SettingRow.vue'
import Select from '@/components/ui/Select.vue'
import Toggle from '@/components/ui/Toggle.vue'
import { askOnOpen, canKeepAwake, wake } from '@/lib/awake'
import type { Units } from '@/lib/format'
import { adopt } from '@/lib/scanLink'
import { useQueryTab, type SettingsTab } from '@/lib/settingsTabs'
import { useSideNav, type NavMode } from '@/lib/sidenav'
import { useChartViewStore } from '@/stores/chartView'
import { usePrefsStore } from '@/stores/prefs'
import { useLanguage } from '@/lib/language'
import { host, N, t } from '@/lib/i18n'
import { KINDS } from '@/lib/notify'
import { usePush } from '@/lib/push'
import { useNotifyStore } from '@/stores/notify'
import type { NoticeKind } from '@/types'

const prefs = usePrefsStore()
const nav = useSideNav()
const chart = useChartViewStore()
const app = useAppStore()

const UNITS = computed<{ value: Units; text: string }[]>(() => [
  { value: 'cjk', text: t('common.cjkUnits') },
  { value: 'en', text: t('common.enUnits') },
])
const SMOOTH = computed(() => [...[0.25, 0.5, 1, 3, 5].map((n) => ({ value: n, text: t('common.secondsN', { n }) }))])
const NAV = computed<{ value: NavMode; text: string }[]>(() => [
  { value: 'full', text: t('viewerSettings.iconsAndNames') },
  { value: 'icon', text: t('viewerSettings.iconsOnly') },
  { value: 'hidden', text: t('common.hide') },
])
/** This device's language: its own, whatever the host's is (the side menu offers the same). */
const lang = useLanguage()
const LANG_OPTIONS = lang.options
const language = lang.model

// Each is a switch on a preference this device remembers; a change is kept at once.
const showPets = computed({ get: () => prefs.showPets, set: (v: boolean) => void prefs.setPrefs({ showPets: v }) })
const foldPets = computed({ get: () => prefs.foldPets, set: (v: boolean) => void prefs.setPrefs({ foldPets: v }) })
const hideSmall = computed({ get: () => prefs.hideSmall, set: (v: boolean) => void prefs.setPrefs({ hideSmall: v }) })
const hideMembershipMissions = computed({
  get: () => prefs.hideMembershipMissions,
  set: (v: boolean) => void prefs.setPrefs({ hideMembershipMissions: v }),
})
const units = computed({ get: () => prefs.units, set: (v: Units) => void prefs.setPrefs({ units: v }) })
const smoothSecs = computed({ get: () => prefs.smoothSecs, set: (v: number) => void prefs.setPrefs({ smoothSecs: v }) })
// The side menu is a drawer on a phone, with no mode to choose.
const awake = canKeepAwake()
// This device's own choices about notices: kept here and told to the host, which never changes them.
const notify = useNotifyStore()
const toasts = computed({
  get: () => notify.prefs.toasts,
  set: (v: boolean) => (notify.prefs = { ...notify.prefs, toasts: v }),
})
/** A kind pops up here unless muted. */
const popsHere = (k: NoticeKind) => !notify.prefs.muted.includes(k)
function setPops(k: NoticeKind, on: boolean) {
  const muted = notify.prefs.muted.filter((x) => x !== k)
  notify.prefs = { ...notify.prefs, muted: on ? muted : [...muted, k] }
}
// Web Push to this phone, with its page closed (needs the browser's push and an https page: lib/push.ts).
const push = usePush()
void push.refresh()
const pushHint = computed(() => {
  switch (push.state.value) {
    case 'on':
      return t('viewerSettings.pushEnabled')
    case 'install':
      return t('viewerSettings.iphoneHint')
    case 'denied':
      return t('viewerSettings.permissionDenied')
    case 'unsupported':
      return t('viewerSettings.pushUnsupported')
    default:
      return t('viewerSettings.pushWorksClosed')
  }
})
const TABS: readonly SettingsTab[] = [
  { key: 'display', text: N('common.display'), title: N('common.display') },
  { key: 'combat', text: N('common.combat'), title: N('common.combat') },
  { key: 'progress', text: N('common.progress'), title: N('common.progress') },
  { key: 'character', text: N('common.character'), title: N('common.character') },
  { key: 'notify', text: N('common.notifications'), title: N('common.notifications') },
  { key: 'awake', text: N('viewerSettings.keepScreen'), title: N('viewerSettings.keepScreen') },
  { key: 'link', text: N('viewerSettings.connection'), title: N('viewerSettings.connection') },
  { key: 'about', text: N('common.about'), title: N('common.aboutMmk') },
]
const tab = useQueryTab(TABS, 'display')
/** No screen-on tab where this browser cannot keep the screen on. */
const tabs = computed(() => TABS.filter((x) => x.key !== 'awake' || awake))
// Scan the host's QR code again: a new access key (or the admin one) for this device.
const scanning = ref(false)
</script>

<template>
  <SettingsShell v-model:tab="tab" :tabs="tabs">
    <template #intro="{ tab: tb }">
      <p v-if="tb.key === 'notify'" mb-2 text-xs text-muted>
        {{ t('viewerSettings.popUpsHint') }}
      </p>
    </template>
    <template #default="{ tab: tb }">
      <template v-if="tb.key === 'display'">
        <SettingRow :title="t('settings.general.language')">
          <Select v-model="language" :options="LANG_OPTIONS" :label="t('settings.general.language')" min-w-40 w-max max-w-full />
        </SettingRow>
        <SettingRow :title="t('settings.general.units')">
          <Select v-model="units" :options="UNITS" :label="t('settings.general.units')" w-40 />
        </SettingRow>
        <SettingRow v-if="!nav.drawer.value" :title="t('viewerSettings.sideMenu')">
          <Select v-model="nav.saved.value" :options="NAV" :label="t('viewerSettings.sideMenu')" w-40 />
        </SettingRow>
      </template>
      <template v-else-if="tb.key === 'combat'">
        <SettingRow :title="t('settings.fights.showPets')" toggle>
          <Toggle v-model="showPets" :label="t('settings.fights.showPets')" />
        </SettingRow>
        <SettingRow :title="t('settings.fights.mergeSummons')" toggle>
          <Toggle v-model="foldPets" :label="t('settings.fights.mergeSummons')" />
        </SettingRow>
        <SettingRow :title="t('common.hideUnder1')" :hint="t('common.rosterHideNote')" toggle>
          <Toggle v-model="hideSmall" :label="t('common.hideUnder1')" />
        </SettingRow>
        <SettingRow :title="t('settings.fights.smoothing')" :hint="t('common.notFinerThanDps')">
          <Select v-model="smoothSecs" :options="SMOOTH" :label="t('settings.fights.smoothing')" w-40 />
        </SettingRow>
        <SettingRow :title="t('common.summaryCardsCountOnly')" toggle>
          <Toggle v-model="prefs.personal" :label="t('common.summaryCardsCountOnly')" />
        </SettingRow>
        <SettingRow :title="t('viewerSettings.dpsChartZoom')">
          <button type="button" class="btn" @click="chart.reset()">{{ t('viewerSettings.reset') }}</button>
        </SettingRow>
      </template>
      <template v-else-if="tb.key === 'progress'">
        <SettingRow :title="t('settings.progress.hideMembership')" toggle>
          <Toggle v-model="hideMembershipMissions" :label="t('settings.progress.hideMembership')" />
        </SettingRow>
      </template>
      <template v-else-if="tb.key === 'character'">
        <SettingRow :title="t('common.walletOnCharacterPage')" below>
          <MoneyChoices grow />
        </SettingRow>
      </template>
      <template v-else-if="tb.key === 'notify'">
        <SettingRow :title="t('viewerSettings.popUps')" toggle>
          <Toggle v-model="toasts" :label="t('viewerSettings.popUps')" />
        </SettingRow>
        <SettingRow v-for="k in KINDS" :key="k.kind" :title="t(k.text)" :off="!toasts" toggle>
          <Toggle
            :model-value="popsHere(k.kind)"
            :label="t(k.text)"
            :disabled="!toasts"
            @update:model-value="setPops(k.kind, !!$event)"
          />
        </SettingRow>
        <SettingRow :title="t('settings.notify.channelPush')" :hint="pushHint" wrap>
          <span v-if="push.error.value" text-xs text-bad role="alert">{{ host(push.error.value) }}</span>
          <span v-else-if="push.tested.value" text-xs text-muted role="status">{{ t('settings.notify.sent') }}</span>
          <button
            v-if="push.state.value === 'off'"
            type="button"
            class="btn"
            :disabled="push.busy.value"
            @click="push.enable"
          >
            {{ t('viewerSettings.enablePush') }}
          </button>
          <template v-else-if="push.state.value === 'on'">
            <button type="button" class="btn" :disabled="push.busy.value" @click="push.test">
              {{ t('viewerSettings.testPush') }}
            </button>
            <button type="button" class="btn" :disabled="push.busy.value" @click="push.disable">
              {{ t('viewerSettings.disablePush') }}
            </button>
          </template>
        </SettingRow>
      </template>
      <template v-else-if="tb.key === 'awake'">
        <SettingRow :title="t('viewerSettings.askOnOpen')" toggle>
          <Toggle v-model="askOnOpen" :label="t('viewerSettings.askOnOpen')" />
        </SettingRow>
        <SettingRow :title="t('viewerSettings.keepOnNow')" :hint="t('viewerSettings.keepOnRelease')">
          <button type="button" class="btn" @click="wake()">{{ t('viewerSettings.keepOn') }}</button>
        </SettingRow>
      </template>
      <template v-else-if="tb.key === 'link'">
        <SettingRow :title="t('common.scanQrCodeAgain')" :hint="t('viewerSettings.rescanHint')">
          <button type="button" class="btn" @click="scanning = true">{{ t('viewerSettings.scan') }}</button>
        </SettingRow>
      </template>
      <template v-else-if="tb.key === 'about'">
        <BuildRows />
      </template>
    </template>
    <template v-if="app.admin" #footer>
      <!-- With the admin key: to the host's settings. -->
      <ModeSwitch mr-auto />
    </template>
    <template #extra>
      <ScanDialog v-model:open="scanning" @scanned="adopt" />
    </template>
  </SettingsShell>
</template>
