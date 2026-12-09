<script setup lang="ts">
// A viewer's settings (the remote view opened from another device): how this device shows things, kept on the
// device only. Nothing here reaches the app, whose own settings stay on the host (with the admin key, a switch
// below goes to those). Changes apply at once. In tabs like the host's settings page.
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from 'reka-ui'
import { computed, ref } from 'vue'
import { useRoute } from 'vue-router'
import ModeSwitch from '@/components/ModeSwitch.vue'
import { useNarrow } from '@/lib/media'
import { useTabSwipe } from '@/lib/tabSwipe'
import { useAppStore } from '@/stores/app'
import BuildRows from '@/components/BuildRows.vue'
import ScanDialog from '@/components/ScanDialog.vue'
import MoneyChoices from '@/components/MoneyChoices.vue'
import SettingRow from '@/components/SettingRow.vue'
import Select from '@/components/ui/Select.vue'
import Toggle from '@/components/ui/Toggle.vue'
import { askOnOpen, canKeepAwake, wake } from '@/lib/awake'
import type { Units } from '@/lib/format'
import { useBack, useEscape } from '@/lib/nav'
import { adopt } from '@/lib/scanLink'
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
const back = useBack()
const app = useAppStore()
const narrow = useNarrow()
const root = ref<HTMLElement | null>(null)
useEscape(back)

const UNITS = computed<{ value: Units; text: string }[]>(() => [
  { value: 'cjk', text: t('萬、億') },
  { value: 'en', text: 'K、M、B' },
])
const SMOOTH = computed(() => [...[0.25, 0.5, 1, 3, 5].map((n) => ({ value: n, text: t('{n} 秒', { n }) }))])
const NAV = computed<{ value: NavMode; text: string }[]>(() => [
  { value: 'full', text: t('圖示與名稱') },
  { value: 'icon', text: t('僅圖示') },
  { value: 'hidden', text: t('隱藏') },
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
const toasts = computed({ get: () => notify.prefs.toasts, set: (v: boolean) => (notify.prefs = { ...notify.prefs, toasts: v }) })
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
      return t('這支手機已啟用推播。')
    case 'install':
      return t('iPhone 要先用 Safari 的「分享」→「加入主畫面」，再從主畫面的 MMK 開啟這一頁（需要 iOS 16.4 以上）。')
    case 'denied':
      return t('這支手機拒絕了通知權限。請到手機的設定裡允許 MMK 的通知，再回來啟用。')
    case 'unsupported':
      return t('這個瀏覽器或連線不支援推播。需要 HTTPS 連線（例如 Tailscale 的網址）。')
    default:
      return t('在這支手機啟用推播，關掉頁面也收得到通知。')
  }
})
const TABS = [
  { key: 'display', text: N('顯示'), title: N('顯示') },
  { key: 'notify', text: N('通知'), title: N('通知') },
  { key: 'awake', text: N('螢幕常亮'), title: N('螢幕常亮') },
  { key: 'link', text: N('連線'), title: N('連線') },
  { key: 'about', text: N('關於'), title: N('關於 MMK') },
] as const
const route = useRoute()
// Opened at a tab (the bell's 通知設定: ?tab=notify).
const tab = ref<string>(typeof route.query.tab === 'string' && TABS.some((x) => x.key === route.query.tab) ? route.query.tab : 'display')
/** No screen-on tab where this browser cannot keep the screen on. */
const tabs = computed(() => TABS.filter((x) => x.key !== 'awake' || awake))
// On a phone the tabs are a row on top: swipe sideways over the page to the next.
const pane = ref<HTMLElement | null>(null)
useTabSwipe(root, () => tabs.value.map((x) => x.key), tab, narrow, pane)
// Scan the host's QR code again: a new access key (or the admin one) for this device.
const scanning = ref(false)
</script>

<template>
  <!-- A side list of sections (a row of tabs on top when narrow), each a group of rows: text left, control right. -->
  <TabsRoot
    ref="root"
    v-model="tab"
    as="main"
    :orientation="narrow ? 'horizontal' : 'vertical'"
    class="page max-sm:flex-col"
    min-h-0
    flex
    overflow-hidden
  >
    <TabsList
      :aria-label="t('設定分類')"
      flex
      flex-col
      gap-0.5
      w-32
      shrink-0
      px-2
      py-3
      bg-panel
      border-r
      border-line
      class="max-sm:(flex-row w-auto px-2 py-0.5 overflow-x-auto border-r-0 border-b)"
      :class="narrow ? 'bleed-app' : ''"
    >
      <TabsTrigger
        v-for="tb in tabs"
        :key="tb.key"
        :value="tb.key"
        relative
        text-left
        rounded-lg
        px-3
        py-2
        text-muted
        cursor-pointer
        whitespace-nowrap
        class="max-sm:(flex-1 text-center py-1) hover:(bg-raised text-text) data-[state=active]:(bg-raised text-text) before:(content-empty absolute left-0 inset-y-2 w-1 rounded-full) data-[state=active]:before:bg-accent max-sm:before:(inset-y-auto bottom-0 inset-x-3 w-auto h-0.5)"
      >
        {{ t(tb.text) }}
      </TabsTrigger>
    </TabsList>
    <div flex-1 flex flex-col min-w-0 min-h-0>
      <div ref="pane" flex-1 min-h-0 overflow-auto px-6 py-4 max-sm:p-3>
        <TabsContent v-for="tb in tabs" :key="tb.key" :value="tb.key" max-w-2xl outline-none>
          <h3 mb-3 text-base font-semibold>{{ t(tb.title) }}</h3>
          <p v-if="tb.key === 'notify'" mb-2 text-xs text-muted>
            {{ t('只決定這台裝置要不要跳出；有哪些通知、何時通知由主機的設定決定。通知會用這台裝置的語言。') }}
          </p>
          <p v-if="tb.key === 'display'" mb-2 text-xs text-muted>
            {{ t('只改這台裝置的畫面，不會影響主機或其他裝置。') }}
          </p>
          <div class="card" rounded-xl divide-y divide-line>
            <template v-if="tb.key === 'display'">
              <SettingRow
                :title="t('語言')"
                :hint="t('介面的語言。遊戲內的名稱（技能、怪物等）依遊戲客戶端而定，不會翻譯。')"
              >
                <Select v-model="language" :options="LANG_OPTIONS" :label="t('語言')" min-w-40 w-max max-w-full />
              </SettingRow>
              <SettingRow :title="t('數字單位')" :hint="t('萬、億或 K、M、B。')">
                <Select v-model="units" :options="UNITS" :label="t('數字單位')" w-40 />
              </SettingRow>
              <SettingRow :title="t('列出寵物')" :hint="t('在輸出排行與 DPS 圖中顯示寵物。')" toggle>
                <Toggle v-model="showPets" :label="t('列出寵物')" />
              </SettingRow>
              <SettingRow :title="t('召喚物併入主人')" :hint="t('戰鬥分析的名單把寵物與NPC算進主人那一列。')" toggle>
                <Toggle v-model="foldPets" :label="t('召喚物併入主人')" />
              </SettingRow>
              <SettingRow
                :title="t('隱藏 <1%')"
                :hint="t('戰鬥分析的名單超過 12 列時，占比不到 1% 的先不列出，名單底下可點開。')"
                toggle
              >
                <Toggle v-model="hideSmall" :label="t('隱藏 <1%')" />
              </SettingRow>
              <SettingRow
                :title="t('隱藏會員任務')"
                :hint="t('帳號沒有任務所需的會籍時，每日／每週不列出這些任務。每日／每週頁上的開關是同一個設定。')"
                toggle
              >
                <Toggle v-model="hideMembershipMissions" :label="t('隱藏會員任務')" />
              </SettingRow>
              <SettingRow
                :title="t('角色資訊的貨幣')"
                :hint="t('角色資訊頁要顯示錢包裡的哪些貨幣。角色資訊頁點貨幣列是同一個設定。')"
                below
              >
                <MoneyChoices grow />
              </SettingRow>
              <SettingRow
                :title="t('曲線平滑')"
                :hint="t('取最近幾秒的平均。短於 DPS 圖一點的時間，曲線不會更細（見「DPS 圖精細度」）。')"
              >
                <Select v-model="smoothSecs" :options="SMOOTH" :label="t('曲線平滑')" w-40 />
              </SettingRow>
              <SettingRow
                :title="t('摘要卡片只算自己')"
                :hint="t('傷害統計頁的摘要卡片只算自己的角色，不算整隊。')"
                toggle
              >
                <Toggle v-model="prefs.personal" :label="t('摘要卡片只算自己')" />
              </SettingRow>
              <SettingRow
                v-if="!nav.drawer.value"
                :title="t('側邊選單')"
                :hint="t('寬螢幕才有三種；中等寬度只分顯示圖示或隱藏。')"
              >
                <Select v-model="nav.saved.value" :options="NAV" :label="t('側邊選單')" w-40 />
              </SettingRow>
              <SettingRow :title="t('DPS 圖縮放')" :hint="t('把 DPS 圖的縮放與捲動位置恢復成預設。')">
                <button type="button" class="btn" @click="chart.reset()">{{ t('重設') }}</button>
              </SettingRow>
            </template>
            <template v-else-if="tb.key === 'notify'">
              <SettingRow
                :title="t('跳出通知')"
                :hint="t('通知來時在畫面上跳出。不論開關，通知都會記在右上角鈴鐺的清單裡。')"
                toggle
              >
                <Toggle v-model="toasts" :label="t('跳出通知')" />
              </SettingRow>
              <SettingRow v-for="k in KINDS" :key="k.kind" :title="t(k.text)" :off="!toasts" toggle>
                <Toggle :model-value="popsHere(k.kind)" :label="t(k.text)" :disabled="!toasts" @update:model-value="setPops(k.kind, !!$event)" />
              </SettingRow>
              <SettingRow :title="t('手機推播')" :hint="pushHint" wrap>
                <span v-if="push.error.value" text-xs text-bad role="alert">{{ host(push.error.value) }}</span>
                <span v-else-if="push.tested.value" text-xs text-muted role="status">{{ t('已發出') }}</span>
                <button v-if="push.state.value === 'off'" type="button" class="btn" :disabled="push.busy.value" @click="push.enable">{{ t('在這支手機啟用推播') }}</button>
                <template v-else-if="push.state.value === 'on'">
                  <button type="button" class="btn" :disabled="push.busy.value" @click="push.test">{{ t('測試推播') }}</button>
                  <button type="button" class="btn" :disabled="push.busy.value" @click="push.disable">{{ t('關閉推播') }}</button>
                </template>
              </SettingRow>
            </template>
            <template v-else-if="tb.key === 'awake'">
              <SettingRow
                :title="t('開啟時詢問')"
                :hint="t('每次開啟或回到前景時詢問是否保持螢幕常亮。關閉後不再詢問，要常亮請按右邊的按鈕。')"
                toggle
              >
                <Toggle v-model="askOnOpen" :label="t('開啟時詢問')" />
              </SettingRow>
              <SettingRow :title="t('現在保持常亮')" :hint="t('離開頁面、切到背景後會解除。')">
                <button type="button" class="btn" @click="wake()">{{ t('保持常亮') }}</button>
              </SettingRow>
            </template>
            <template v-else-if="tb.key === 'link'">
              <SettingRow
                :title="t('重新掃描 QR code')"
                :hint="t('換密鑰或換成管理模式時，用相機重新掃描主機「用手機開啟」的 QR code。')"
              >
                <button type="button" class="btn" @click="scanning = true">{{ t('掃描') }}</button>
              </SettingRow>
            </template>
            <template v-else-if="tb.key === 'about'">
              <BuildRows />
            </template>
          </div>
        </TabsContent>
      </div>
      <footer flex items-center justify-end gap-2 px-6 py-2 bg-panel border-t border-line max-sm:px-3>
        <!-- With the admin key: to the host's settings. -->
        <ModeSwitch v-if="app.admin" mr-auto />
        <button type="button" class="btn" min-w-20 @click="back">{{ t('關閉') }}</button>
      </footer>
    </div>
    <ScanDialog v-model:open="scanning" @scanned="adopt" />
  </TabsRoot>
</template>
