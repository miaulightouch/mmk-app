<script setup lang="ts">
// A viewer's settings (the remote view opened from another device): how this device shows things, kept on the
// device only. Nothing here reaches the app, whose own settings stay on the host. Changes apply at once.
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useAppStore } from '@/stores/app'
import BuildRows from '@/components/BuildRows.vue'
import ScanDialog from '@/components/ScanDialog.vue'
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
import { LANGS, langPref, setLangPref, t, type LangPref } from '@/lib/i18n'

const prefs = usePrefsStore()
const nav = useSideNav()
const chart = useChartViewStore()
const back = useBack()
const router = useRouter()
const app = useAppStore()
useEscape(back)

const UNITS = computed<{ value: Units; text: string }[]>(() => [
  { value: 'cjk', text: t('萬、億') },
  { value: 'en', text: 'K、M、B' },
])
const SMOOTH = computed(() => [
  ...[0.25, 0.5, 1, 3, 5].map((n) => ({ value: n, text: t('{n} 秒', { n }) })),
])
const NAV = computed<{ value: NavMode; text: string }[]>(() => [
  { value: 'full', text: t('圖示與名稱') },
  { value: 'icon', text: t('僅圖示') },
  { value: 'hidden', text: t('隱藏') },
])
/** This device's language: its own, whatever the host's is. */
const LANG_OPTIONS = computed<{ value: LangPref; text: string }[]>(() => [
  { value: 'auto', text: t('自動（依瀏覽器）') },
  { value: 'region', text: t('自動（跟隨遊戲版本）') },
  ...LANGS,
])
const language = computed({ get: () => langPref.value, set: (v: LangPref) => setLangPref(v) })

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
// Scan the host's QR code again: a new access key (or the admin one) for this device.
const scanning = ref(false)
</script>

<template>
  <main class="page" min-h-0 overflow-auto px-6 py-4 max-sm:p-3>
    <div max-w-2xl mx-auto grid gap-4>
      <section aria-labelledby="vs-display">
        <h3 id="vs-display" mb-3 text-base font-semibold>{{ t('顯示') }}</h3>
        <p mb-2 text-xs text-muted>{{ t('只改這台裝置的畫面，不會影響主機或其他裝置。') }}</p>
        <div class="card" rounded-xl divide-y divide-line>
          <SettingRow
            :title="t('語言')"
            :hint="t('介面的語言。遊戲內的名稱（技能、怪物等）依遊戲客戶端而定，不會翻譯。')"
          >
            <Select v-model="language" :options="LANG_OPTIONS" :label="t('語言')" w-40 />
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
          <SettingRow :title="t('曲線平滑')" :hint="t('取最近幾秒的平均。短於 DPS 圖一點的時間，曲線不會更細（見「DPS 圖精細度」）。')">
            <Select v-model="smoothSecs" :options="SMOOTH" :label="t('曲線平滑')" w-40 />
          </SettingRow>
          <SettingRow :title="t('摘要卡片只算自己')" :hint="t('傷害統計頁的摘要卡片只算自己的角色，不算整隊。')" toggle>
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
        </div>
      </section>

      <section v-if="awake" aria-labelledby="vs-awake">
        <h3 id="vs-awake" mb-3 text-base font-semibold>{{ t('螢幕常亮') }}</h3>
        <div class="card" rounded-xl divide-y divide-line>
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
        </div>
      </section>
      <!-- Where the host has allowed it (遠端檢視 in its settings). -->
      <section v-if="app.admin" aria-labelledby="vs-host">
        <h3 id="vs-host" mb-3 text-base font-semibold>{{ t('主機設定') }}</h3>
        <div class="card" rounded-xl divide-y divide-line>
          <SettingRow
            :title="t('MMK 的設定')"
            :hint="t('修改主機上的設定，所有裝置都會套用。遠端檢視本身、網路卡、錄檔與擴充只能在主機上修改。')"
          >
            <button type="button" class="btn" @click="router.push({ name: 'host-settings' })">{{ t('開啟') }}</button>
          </SettingRow>
        </div>
      </section>
      <section aria-labelledby="vs-link">
        <h3 id="vs-link" mb-3 text-base font-semibold>{{ t('連線') }}</h3>
        <div class="card" rounded-xl divide-y divide-line>
          <SettingRow
            :title="t('重新掃描 QR code')"
            :hint="t('換密鑰或換成管理模式時，用相機重新掃描主機「用手機開啟」的 QR code。')"
          >
            <button type="button" class="btn" @click="scanning = true">{{ t('掃描') }}</button>
          </SettingRow>
        </div>
      </section>
      <section aria-labelledby="vs-about">
        <h3 id="vs-about" mb-3 text-base font-semibold>{{ t('關於 MMK') }}</h3>
        <div class="card" rounded-xl divide-y divide-line>
          <BuildRows />
        </div>
      </section>
      <footer flex justify-end>
        <button type="button" class="btn" min-w-20 @click="back">{{ t('關閉') }}</button>
      </footer>
      <ScanDialog v-model:open="scanning" @scanned="adopt" />
    </div>
  </main>
</template>
