<script setup lang="ts">
// Settings, one page in tabs so nothing scrolls. Saving stays on the page, in the same tab, and says so.
// The form starts as a copy of the app's settings: their defaults live in the app only (src-tauri/src/lib.rs).
import { TabsContent, TabsList, TabsRoot, TabsTrigger } from 'reka-ui'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import BuildRows from '@/components/BuildRows.vue'
import ModeSwitch from '@/components/ModeSwitch.vue'
import Modal from '@/components/ui/Modal.vue'
import MoneyChoices from '@/components/MoneyChoices.vue'
import SettingRow from '@/components/SettingRow.vue'
import Icon from '@/components/Icon.vue'
import NumberField from '@/components/ui/NumberField.vue'
import ChannelButtons from '@/components/ChannelButtons.vue'
import Select from '@/components/ui/Select.vue'
import Toggle from '@/components/ui/Toggle.vue'
import { api, readOnly } from '@/lib/backend'
import type { DevReplayInfo, RegionInfo } from '@/types'
import type { Units } from '@/lib/format'
import { useNarrow, useWide } from '@/lib/media'
import { useTabSwipe } from '@/lib/tabSwipe'
import { useExtensions } from '@/lib/extensions'
import ExtensionSettings from '@/components/ExtensionSettings.vue'
import { useBack, useEscape } from '@/lib/nav'
import { useAppStore } from '@/stores/app'
import { useMeterStore } from '@/stores/meter'
import { usePrefsStore } from '@/stores/prefs'
import { useUpdateStore } from '@/stores/update'
import { clockOf, deviceId, minutesOf } from '@/lib/notify'
import type { Channel, Config, DeviceInfo } from '@/types'
import { host, N, t, type LangPref } from '@/lib/i18n'
import { useLanguage } from '@/lib/language'

const app = useAppStore()
const meter = useMeterStore()
const prefs = usePrefsStore()
const update = useUpdateStore()
const back = useBack()
useEscape(back)
const narrow = useNarrow()
// Room for the places' names beside their icons (else the icons alone, with the legend above the rows).
const wide = useWide()
const root = ref<HTMLElement | null>(null)
/** Opened from another device, where the host allows it: the host's settings that are safe to change from there.
 * What could lock the viewer out is not shown, and the app refuses it too (`Config::for_remote`); the display
 * preferences are the viewer's own page's. */
const remote = readOnly()

const TABS = [
  { key: 'capture', text: N('擷取'), title: N('網路擷取') },
  { key: 'display', text: N('顯示'), title: N('顯示') },
  { key: 'combat', text: N('戰鬥'), title: N('戰鬥') },
  { key: 'progress', text: N('進度'), title: N('進度') },
  { key: 'character', text: N('角色'), title: N('角色') },
  { key: 'notify', text: N('通知'), title: N('通知') },
  { key: 'overlay', text: N('懸浮窗'), title: N('懸浮窗') },
  { key: 'web', text: N('遠端檢視'), title: N('遠端檢視') },
  { key: 'ext', text: N('擴充元件'), title: N('擴充元件') },
  { key: 'dev', text: N('開發'), title: N('開發用') },
  { key: 'about', text: N('關於'), title: N('關於 MMK') },
] as const
/** Tabs a viewer sees but cannot change: the app refuses it too (`Config::for_remote`). */
const HOST_ONLY: string[] = ['web', 'ext', 'dev', 'about']
const route = useRoute()
// Opened at a tab (the bell's 通知設定: ?tab=notify).
const tab = ref<string>(
  typeof route.query.tab === 'string' && TABS.some((x) => x.key === route.query.tab) ? route.query.tab : 'capture',
)
/** The dev tab in dev builds (where `dev` is known), and in others while recordings are left to find. */
const tabs = computed(() => TABS.filter((x) => (x.key !== 'dev' || dev.value || hasCaptures.value) && (x.key !== 'overlay' || !remote)))
// On a phone the tabs are a row on top: swipe sideways over the page to the next.
const pane = ref<HTMLElement | null>(null)
useTabSwipe(root, () => tabs.value.map((x) => x.key), tab, narrow, pane)

/** Tailscale is installed here, so its integration can be turned on; asked when the 遠端檢視 tab opens. */
const tailscale = ref(false)
watch(tab, (now) => {
  if (now === 'web')
    void api.tailscaleInstalled().then(
      (x) => (tailscale.value = x),
      () => {},
    )
})
/** Under the Tailscale button. */
const tailscaleHint = computed(() => {
  if (!tailscale.value && !form.value?.webTailscale) return t('這台電腦沒有安裝 Tailscale。')
  return t('手機推播與螢幕常亮需要 HTTPS；先在 Tailscale 管理後台開啟 HTTPS 憑證。')
})

// The app looks for updates at start and every few hours; again here if no look has got through yet.
watch(tab, (now) => {
  if (now !== 'about') return
  if (!update.checked) void update.check()
})
/** Where the update stands, under 更新. */
const updateText = computed(() => {
  if (update.reopen) return t('已更新到 v{v}，請關閉後重新開啟 MMK。', { v: update.latest ?? '' })
  if (update.installing)
    return update.progress === null ? t('下載中…') : t('下載中 {n}%', { n: Math.round(update.progress * 100) })
  if (update.error) return host(update.error)
  if (update.checking) return t('檢查中…')
  if (update.latest) return t('有新版本 v{v}。', { v: update.latest })
  return update.checked ? t('已是最新版本。') : ''
})

/** The game's services: which one MMK follows this run, and which clients run. */
const region = ref<RegionInfo | null>(null)
const regionName = (x: string) => (x === 'tw' ? t('台版') : x === 'jp' ? t('日版') : x)
const REGIONS = computed(() => [
  { value: 'auto', text: t('自動') },
  { value: 'tw', text: t('台版') },
  { value: 'jp', text: t('日版') },
])
/** Under 遊戲版本. */
const regionHint = computed(() => {
  const r = region.value
  if (!r) return t('自動：跟隨執行中的遊戲。')
  const running = r.running.length ? t('（執行中：{names}）', { names: r.running.map(regionName).join(t('、')) }) : ''
  const change = form.value && form.value.region !== r.setting ? t('儲存後會重新啟動。') : t('切換會重新啟動。')
  return t('目前跟隨{name}{running}。{change}', {
    name: regionName(r.active),
    running,
    change,
  })
})

const HINT = N('自動偵測有遊戲流量的網路卡。')
const devices = ref<DeviceInfo[]>([])
/** Under the network adapter: a text kept as what it says is, so a change of language reaches it. */
const msg = ref<() => string>(() => t(HINT))
/** What went wrong with the last action on this page, shown above the buttons. */
const error = ref('')
/** Saved just now: shown beside the buttons until the form is changed again or a few seconds pass. */
const saved = ref(false)
let savedTimer: ReturnType<typeof setTimeout> | undefined

/** The app's settings, and this device's display preferences. */
type Form = Config & {
  showPets: boolean
  smoothSecs: number
  units: Units
  foldPets: boolean
  hideSmall: boolean
  hideMembershipMissions: boolean
}
const form = ref<Form | null>(null)
/** The extensions found at start (none while they were off). */
const extensions = useExtensions()

function fill(c: Config) {
  form.value = {
    ...(JSON.parse(JSON.stringify(c)) as Config),
    // Empty: detected each time the game starts.
    device: (c.deviceManual && c.device) || '',
    recordFields: !!c.recordFields,
    showPets: prefs.showPets,
    smoothSecs: prefs.smoothSecs,
    units: prefs.units,
    foldPets: prefs.foldPets,
    hideSmall: prefs.hideSmall,
    hideMembershipMissions: prefs.hideMembershipMissions,
  }
}
// Opened straight from a link, the settings may come a moment later.
if (app.config) fill(app.config)
else {
  const stop = watch(
    () => app.config,
    (c) => {
      if (!c) return
      fill(c)
      stop()
    },
  )
}

function pick(name: string) {
  if (form.value) form.value.device = name
  picking.value = false
}

async function detect() {
  msg.value = () => t('偵測中…')
  try {
    const found = await api.detectDevices()
    const names = found.map((d) => d.description).join('、')
    msg.value = found.length ? () => t('有遊戲流量：{names}', { names }) : () => t('沒有遊戲流量，請先進入遊戲世界。')
  } catch (e) {
    msg.value = () => host(String(e))
  }
}

/** A number typed in the form; what was saved before when the field is empty or zero. */
const or = (v: unknown, prev: number) => Number(v) || prev
const atLeast1 = (v: unknown, prev: number) => Math.max(1, Math.round(or(v, prev)))

async function save() {
  const f = form.value
  const c = app.config
  if (!f || !c) return
  const { showPets, smoothSecs, units, foldPets, hideSmall, hideMembershipMissions, ...cfg } = f
  const chartActors = Math.min(32, atLeast1(cfg.chartActors, c.chartActors))
  const restep = cfg.chartStep !== c.chartStep || chartActors !== c.chartActors
  error.value = ''
  try {
    await prefs.setPrefs({ showPets, smoothSecs, units, foldPets, hideSmall, hideMembershipMissions })
    await app.saveConfig({
      ...cfg,
      // Kept at once, not with the form (the side menu changes it too).
      language: readOnly() ? cfg.language : c.language,
      device: cfg.device || null,
      deviceManual: !!cfg.device,
      deviceDescription: devices.value.find((d) => d.name === cfg.device)?.description || null,
      port: or(cfg.port, c.port),
      idleSecs: or(cfg.idleSecs, c.idleSecs),
      chartActors,
      historyDays: atLeast1(cfg.historyDays, c.historyDays),
      recordFields: !!cfg.recordFields,
      captureDays: atLeast1(cfg.captureDays, c.captureDays),
      captureCount: atLeast1(cfg.captureCount, c.captureCount),
      captureDir: (cfg.captureDir ?? '').trim(),
      webPort: Math.min(65535, Math.max(1024, Math.round(or(cfg.webPort, c.webPort)))),
      prefs: c.prefs ?? null,
    })
    if (restep) await meter.refresh()
  } catch (e) {
    error.value = t('儲存失敗：{e}', { e: host(String(e)) })
    return
  }
  // What was kept (numbers put back in range, the key made), and the page stays where it is.
  if (app.config) fill(app.config)
  saved.value = true
  clearTimeout(savedTimer)
  savedTimer = setTimeout(() => (saved.value = false), 3000)
}
// Changed again after saving: no longer what was saved. (The form put back after saving is a new object.)
watch(
  form,
  (now, old) => {
    if (now === old && saved.value) {
      saved.value = false
      clearTimeout(savedTimer)
    }
  },
  { deep: true },
)
onBeforeUnmount(() => clearTimeout(savedTimer))

/** A new access key (for viewing or for admin mode): links made with the old one stop working once saved. */
function newKey(which: 'webKey' | 'webAdminKey') {
  if (form.value)
    form.value[which] = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
      b.toString(16).padStart(2, '0'),
    ).join('')
}
// Admin mode turned on for the first time: its key is made at once, to show.
watch(
  () => form.value?.webAdmin,
  (on) => {
    if (on && form.value && !form.value.webAdminKey) newKey('webAdminKey')
  },
)

async function openCaptures() {
  error.value = ''
  try {
    await api.openCapturesDir()
  } catch (e) {
    error.value = t('無法開啟封包記錄檔資料夾：{e}', { e: host(String(e)) })
  }
}

async function openExtensions() {
  error.value = ''
  try {
    await api.extOpenDir()
  } catch (e) {
    error.value = t('無法開啟擴充元件資料夾：{e}', { e: host(String(e)) })
  }
}

/** Choices of the selects below. */
/** The chosen adapter's name, under 網路卡 (the whole of it in the tooltip). */
const deviceName = computed(
  () => deviceOptions.value.find((o) => o.value === form.value?.device)?.text ?? form.value?.device ?? '',
)
/** The adapter list's dialog. */
const picking = ref(false)
const deviceOptions = computed(() => [
  { value: '', text: t('自動偵測') },
  ...devices.value.map((d) => ({ value: d.name, text: d.description || d.name })),
])
const STEPS = computed(() => [1, 0.5, 0.25, 0.2, 0.1].map((s) => ({ value: s, text: t('每 {n} 秒一點', { n: s }) })))
const SMOOTH = computed(() => [...[0.25, 0.5, 1, 3, 5].map((n) => ({ value: n, text: t('{n} 秒', { n }) }))])
const UNITS = computed<{ value: Units; text: string }[]>(() => [
  { value: 'cjk', text: t('萬、億') },
  { value: 'en', text: 'K、M、B' },
])
const CLOSE_ACTIONS = computed(() => [
  { value: 'tray' as const, text: t('收進系統匣') },
  { value: 'exit' as const, text: t('結束程式') },
])
const LIMIT_BY = computed(() => [
  { value: 'days' as const, text: t('最近幾天') },
  { value: 'count' as const, text: t('最近幾份') },
])
/** The app's language (the tray menu follows it): the one the side menu offers, kept at once. The host's own, also
 * when this page is a viewer's with the admin key. */
const lang = useLanguage()
const language = computed<LangPref>({
  get: () => (readOnly() ? (form.value?.language ?? 'auto') : lang.model.value),
  set: (v) => {
    if (readOnly()) {
      if (form.value) form.value.language = v
    } else lang.model.value = v
  },
})
const LANG_OPTIONS = lang.options

/** The notices made, each with how long before its moment (barter's stock is back at the shop's reset: no lead). */
const NOTICE_ROWS = [
  { key: 'altering', title: N('加工單件完成') },
  { key: 'alteringAll', title: N('加工全部完成') },
  { key: 'daily', title: N('每日任務未完成') },
  { key: 'weekly', title: N('每週任務未完成') },
  { key: 'barter', title: N('以物易物可再買') },
  { key: 'quest', title: N('任務快結束') },
] as const
/** Quiet hours, as the time fields show them. */
const quietFrom = computed({
  get: () => clockOf(form.value?.notify.quiet.from ?? 0),
  set: (v: string) => form.value && (form.value.notify.quiet.from = minutesOf(v, form.value.notify.quiet.from)),
})
const quietTo = computed({
  get: () => clockOf(form.value?.notify.quiet.to ?? 0),
  set: (v: string) => form.value && (form.value.notify.quiet.to = minutesOf(v, form.value.notify.quiet.to)),
})
/** Where a notice can go; Web Push (to a phone, also with its page closed) is offered but not provided yet. */
const CHANNELS = computed(() => [
  { value: 'app' as Channel, text: t('APP 通知'), icon: 'window' as const },
  { value: 'remote' as Channel, text: t('遠端檢視通知'), icon: 'globe' as const },
  { value: 'native' as Channel, text: t('Windows 通知'), icon: 'desktop' as const },
  { value: 'push' as Channel, text: t('手機推播'), icon: 'phone' as const, note: pushDevices.value ? undefined : t('尚無手機啟用') },
  { value: 'overlay' as Channel, text: t('懸浮窗通知'), icon: 'pin' as const },
])
/** Where the rules send notices now (as set here, saved or not): where a try goes. */
const chosenChannels = computed(() => {
  const n = form.value?.notify
  if (!n) return []
  const all = new Set(NOTICE_ROWS.flatMap((r) => n[r.key].channels))
  return CHANNELS.value.map((c) => c.value).filter((c) => all.has(c))
})
// Web Push is turned on from each phone (its own settings page); here, how many phones the host sends to.
const pushDevices = ref(0)
watch(
  tab,
  (now) =>
    now === 'notify' &&
    void api
      .pushStatus(deviceId())
      .then((s) => (pushDevices.value = s.devices))
      .catch(() => {}),
  { immediate: true },
)
const tried = ref(false)
async function tryNotice() {
  await api.notifyTry(chosenChannels.value).catch(() => {})
  tried.value = true
  setTimeout(() => (tried.value = false), 3000)
}

// Replaying a recording in place of capturing: dev builds only (devRecordings fails in others).
/** What can be replayed; null in release builds, where the section is left out. */
const dev = ref<DevReplayInfo | null>(null)
/** The recordings folder holds files (kept by a dev build or an earlier version). */
const hasCaptures = ref(false)
const recording = ref('')
const speed = ref(1)
const SPEEDS = [1, 2, 4, 8, 16].map((s) => ({ value: s, text: `×${s}` }))
// A name in both folders is marked with the one it is in.
const recordingOptions = computed(() => {
  const list = dev.value?.recordings ?? []
  const twice = new Set(list.filter((r, i) => list.findIndex((o) => o.name === r.name) !== i).map((r) => r.name))
  const dir = dev.value?.dataDir
  return list.map((r) => {
    const where = twice.has(r.name) ? (dir && r.path.startsWith(dir) ? t('・本次資料夾') : t('・平常的資料夾')) : ''
    return {
      value: r.path,
      text: t('{name}（{mb} MB{where}）', { name: r.name, mb: (r.bytes / 1048576).toFixed(1), where }),
    }
  })
})
/** What the last replay action did, or why it failed. */
const replayMsg = ref('')
const replayFailed = ref(false)
async function replay(path: string | null) {
  replayFailed.value = false
  try {
    await api.devReplay(path, speed.value)
    replayMsg.value = path ? t('開始重播。') : t('已回到擷取。')
  } catch (e) {
    replayMsg.value = host(String(e))
    replayFailed.value = true
  }
}

onMounted(async () => {
  api
    .regionInfo()
    .then((r) => (region.value = r))
    .catch(() => {})
  api
    .hasCaptures()
    .then((h) => (hasCaptures.value = h))
    .catch(() => {})
  api
    .devRecordings()
    .then((d) => {
      dev.value = d
      recording.value = d.recordings[0]?.path ?? ''
    })
    .catch(() => (dev.value = null))
  if (remote) return
  devices.value = await api.listDevices().catch((e) => {
    msg.value = () => host(String(e))
    return []
  })
})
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
    <form flex-1 flex flex-col min-w-0 min-h-0 @submit.prevent="save">
      <div ref="pane" flex-1 min-h-0 overflow-auto px-6 py-4 max-sm:p-3>
        <p v-if="remote && app.config && !app.admin" class="empty">
          {{ t('要用管理模式的連結開啟，才能修改主機設定。') }}
        </p>
        <p v-else-if="!form" class="empty">{{ t('讀取設定中…') }}</p>
        <template v-else>
          <TabsContent v-for="tb in tabs" :key="tb.key" :value="tb.key" max-w-2xl outline-none>
            <h3 mb-3 text-base font-semibold>{{ t(tb.title) }}</h3>
            <p v-if="remote && HOST_ONLY.includes(tb.key)" mb-2 text-xs text-muted>
              {{ t('這一頁只能在主機上修改。') }}
            </p>
            <div class="card" rounded-xl divide-y divide-line>
              <template v-if="tb.key === 'capture'">
                <SettingRow :title="t('遊戲版本')" :hint="regionHint">
                  <Select v-model="form.region" :options="REGIONS" :label="t('遊戲版本')" w-40 />
                </SettingRow>
                <SettingRow :title="t('網路卡')" :hint="remote ? '' : deviceName" one-line>
                  <button type="button" class="btn" :disabled="remote" @click="picking = true">
                    {{ t('選擇網路卡') }}
                  </button>
                </SettingRow>
                <SettingRow :title="t('伺服器連接埠')">
                  <input
                    v-model.number="form.port"
                    class="field"
                    w-20
                    text-right
                    font-mono
                    type="number"
                    min="1"
                    max="65535"
                    :aria-label="t('伺服器連接埠')"
                  />
                </SettingRow>
              </template>

              <template v-else-if="tb.key === 'display'">
                <SettingRow :title="t('語言')" :hint="t('「自動（遊戲版本）」：台版用正體中文、日版用日本語。')">
                  <Select v-model="language" :options="LANG_OPTIONS" :label="t('語言')" min-w-40 w-max max-w-full />
                </SettingRow>
                <SettingRow :title="t('數字單位')">
                  <Select v-model="form.units" :options="UNITS" :label="t('數字單位')" w-40 />
                </SettingRow>
                <SettingRow :title="t('限制更新頻率')" :hint="t('每秒最多更新 10 次。')" toggle>
                  <Toggle v-model="form.throttleUi" />
                </SettingRow>
                <SettingRow :title="t('GPU 加速')" :hint="t('重新啟動 MMK 後生效。')" toggle>
                  <Toggle v-model="form.gpuAcceleration" />
                </SettingRow>
                <SettingRow :title="t('關閉視窗時')" :hint="t('收進系統匣後仍會擷取與記錄。')">
                  <Select v-model="form.closeAction" :options="CLOSE_ACTIONS" :label="t('關閉視窗時')" w-40 />
                </SettingRow>
                <SettingRow :title="t('啟動時收進系統匣')" toggle>
                  <Toggle v-model="form.startInTray" />
                </SettingRow>
              </template>

              <template v-else-if="tb.key === 'combat'">
                <SettingRow :title="t('分成新戰鬥')" :hint="t('經過多久沒有戰鬥就計到下一場。')">
                  <NumberField v-model="form.idleSecs" :unit="t('秒')" :min="1" :max="600" :label="t('分成新戰鬥')" />
                </SettingRow>
                <SettingRow :title="t('戰鬥紀錄保留')">
                  <NumberField
                    v-model="form.historyDays"
                    :unit="t('天')"
                    :min="1"
                    :max="3650"
                    :label="t('戰鬥紀錄保留')"
                  />
                </SettingRow>
                <SettingRow :title="t('記錄野外戰鬥')" :hint="t('關閉時只記錄副本、深淵與團隊副本。')" toggle>
                  <Toggle v-model="form.recordFields" />
                </SettingRow>
                <SettingRow :title="t('列出寵物')" toggle>
                  <Toggle v-model="form.showPets" />
                </SettingRow>
                <SettingRow :title="t('召喚物併入主人')" toggle>
                  <Toggle v-model="form.foldPets" />
                </SettingRow>
                <SettingRow :title="t('隱藏 <1%')" :hint="t('名單超過 12 列時，先隱藏占比不到 1% 的。')" toggle>
                  <Toggle v-model="form.hideSmall" />
                </SettingRow>
                <SettingRow :title="t('DPS 圖畫幾名')" :hint="t('只畫前幾名，自己一定會畫。')">
                  <NumberField
                    v-model="form.chartActors"
                    :unit="t('名')"
                    :min="1"
                    :max="32"
                    :label="t('DPS 圖畫幾名')"
                  />
                </SettingRow>
                <SettingRow :title="t('DPS 圖精細度')" :hint="t('越細越耗資源。')">
                  <Select v-model="form.chartStep" :options="STEPS" :label="t('DPS 圖精細度')" w-40 />
                </SettingRow>
                <SettingRow :title="t('曲線平滑')" :hint="t('不會比「DPS 圖精細度」更細。')">
                  <Select v-model="form.smoothSecs" :options="SMOOTH" :label="t('曲線平滑')" w-40 />
                </SettingRow>
              </template>

              <template v-else-if="tb.key === 'progress'">
                <SettingRow :title="t('隱藏會員任務')" toggle>
                  <Toggle v-model="form.hideMembershipMissions" />
                </SettingRow>
              </template>

              <template v-else-if="tb.key === 'character'">
                <SettingRow :title="t('角色頁的貨幣')" below>
                  <MoneyChoices grow />
                </SettingRow>
              </template>

              <template v-else-if="tb.key === 'notify'">
                <SettingRow :title="t('啟用通知')" toggle>
                  <Toggle v-model="form.notify.enabled" :label="t('啟用通知')" />
                </SettingRow>
                <SettingRow v-if="!wide" :title="t('通知送到哪裡')" :off="!form.notify.enabled" below>
                  <span v-for="c in CHANNELS" :key="c.value" flex items-center gap-1.5 text-sm text-muted><Icon :name="c.icon" :size="16" />{{ c.text }}</span>
                </SettingRow>
                <SettingRow
                  v-for="r in NOTICE_ROWS"
                  :key="r.key"
                  :title="t(r.title)"
                                    :off="!form.notify.enabled"
                  :below="wide"
                  :keep="!wide"
                >
                  <NumberField
                    v-if="r.key !== 'barter'"
                    v-model="form.notify[r.key].leadMins"
                    :unit="t('分')"
                    :min="0"
                    :max="10080"
                    :label="t('{name}：提前幾分鐘', { name: t(r.title) })"
                    :disabled="!form.notify[r.key].channels.length"
                  />
                  <ChannelButtons
                    v-model="form.notify[r.key].channels"
                    :options="CHANNELS"
                    :label="t('{name}：通知到哪裡', { name: t(r.title) })"
                    :text="wide"
                    :disabled="!form.notify.enabled"
                    :class="wide ? '' : 'ml-auto'"
                  />
                </SettingRow>
                <SettingRow :title="t('手機推播')" :hint="t('在手機的遠端檢視設定裡啟用。已啟用 {n} 支。', { n: pushDevices })" />
                <SettingRow
                  :title="t('安靜時段')"
                  :hint="t('這段時間只記在鈴鐺清單，不跳出、不推播。')"
                  :off="!form.notify.enabled"
                  wrap
                >
                  <input
                    v-model="quietFrom"
                    class="field"
                    w-34
                    font-mono
                    type="time"
                    :aria-label="t('安靜時段開始')"
                    :disabled="!form.notify.quiet.on"
                  />
                  <span text-muted>–</span>
                  <input
                    v-model="quietTo"
                    class="field"
                    w-34
                    font-mono
                    type="time"
                    :aria-label="t('安靜時段結束')"
                    :disabled="!form.notify.quiet.on"
                  />
                  <Toggle v-model="form.notify.quiet.on" :label="t('安靜時段')" />
                </SettingRow>
                <SettingRow
                  :title="t('試發一則通知')"
                  :off="!form.notify.enabled || !chosenChannels.length"
                  wrap
                >
                  <span v-if="tried" text-xs text-muted role="status">{{ t('已發出') }}</span>
                  <button
                    type="button"
                    class="btn"
                    :disabled="!form.notify.enabled || !chosenChannels.length"
                    @click="tryNotice"
                  >
                    {{ t('試發') }}
                  </button>
                </SettingRow>
              </template>

              <template v-else-if="tb.key === 'ext'">
                <fieldset class="contents" :disabled="remote">
                  <SettingRow
                    :title="t('載入擴充元件')"
                    :hint="t('擴充元件能讀到擷取的資料，只放信任的。重新啟動後生效。')"
                    toggle
                  >
                    <Toggle v-model="form.extensions" />
                  </SettingRow>
                  <SettingRow v-if="!remote" :title="t('擴充元件資料夾')">
                    <button type="button" class="btn" @click="openExtensions">{{ t('開啟') }}</button>
                  </SettingRow>
                  <ExtensionSettings
                    v-if="extensions.length"
                    v-model:off="form.extensionsOff"
                    v-model:order="form.extensionOrder"
                    :list="extensions"
                    @removed="(id) => (extensions = extensions.filter((e) => e.id !== id))"
                  />
                  <p v-else-if="app.config?.extensions" class="empty">{{ t('沒有擴充元件。') }}</p>
                </fieldset>
              </template>

              <template v-else-if="tb.key === 'overlay'">
                <SettingRow :title="t('通知懸浮窗位置')">
                  <button type="button" class="btn" @click="api.overlayEdit('notice')">{{ t('調整位置') }}</button>
                </SettingRow>
                <SettingRow :title="t('通知停留')">
                  <NumberField v-model="form.overlay.noticeSecs" :unit="t('秒')" :min="0" :max="300" :label="t('通知停留')" />
                </SettingRow>
                <SettingRow :title="t('通知懸浮窗大小')">
                  <NumberField v-model="form.overlay.notice.scale" unit="%" :min="50" :max="300" :label="t('通知懸浮窗大小')" />
                </SettingRow>
                <SettingRow :title="t('傷害排行')" :hint="t('戰鬥中的傷害排行，固定在遊戲上。')" toggle>
                  <Toggle v-model="form.overlay.meter.on" :label="t('傷害排行')" />
                </SettingRow>
                <SettingRow :title="t('傷害排行位置')" :off="!form.overlay.meter.on">
                  <button type="button" class="btn" :disabled="!form.overlay.meter.on" @click="api.overlayEdit('meter')">{{ t('調整位置') }}</button>
                </SettingRow>
                <SettingRow :title="t('傷害排行大小')" :off="!form.overlay.meter.on">
                  <NumberField v-model="form.overlay.meter.frame.scale" unit="%" :min="50" :max="300" :label="t('傷害排行大小')" :disabled="!form.overlay.meter.on" />
                </SettingRow>
                <SettingRow :title="t('傷害排行列數')" :off="!form.overlay.meter.on">
                  <NumberField v-model="form.overlay.meter.rows" unit="" :min="1" :max="10" :label="t('傷害排行列數')" :disabled="!form.overlay.meter.on" />
                </SettingRow>
                <SettingRow :title="t('傷害排行透明度')" :off="!form.overlay.meter.on">
                  <NumberField v-model="form.overlay.meter.opacity" unit="%" :min="30" :max="100" :label="t('傷害排行透明度')" :disabled="!form.overlay.meter.on" />
                </SettingRow>
                <SettingRow :title="t('小地圖')" :hint="t('疊在遊戲的小地圖上：拖到同一位置、調成同樣大小後按「固定」。')" toggle>
                  <Toggle v-model="form.overlay.minimap.on" :label="t('小地圖')" />
                </SettingRow>
                <SettingRow :title="t('小地圖位置')" :off="!form.overlay.minimap.on">
                  <button type="button" class="btn" :disabled="!form.overlay.minimap.on" @click="api.overlayEdit('minimap')">{{ t('調整位置') }}</button>
                </SettingRow>
                <SettingRow :title="t('小地圖大小')" :off="!form.overlay.minimap.on">
                  <NumberField v-model="form.overlay.minimap.frame.scale" unit="%" :min="50" :max="300" :label="t('小地圖大小')" :disabled="!form.overlay.minimap.on" />
                </SettingRow>
                <SettingRow :title="t('小地圖範圍')" :off="!form.overlay.minimap.on">
                  <NumberField v-model="form.overlay.minimap.radius" unit="m" :min="10" :max="100" :label="t('小地圖範圍')" :disabled="!form.overlay.minimap.on" />
                </SettingRow>
                <SettingRow :title="t('標示隊友')" :off="!form.overlay.minimap.on" toggle>
                  <Toggle v-model="form.overlay.minimap.party" :label="t('標示隊友')" :disabled="!form.overlay.minimap.on" />
                </SettingRow>
                <SettingRow :title="t('標示寶箱')" :off="!form.overlay.minimap.on" toggle>
                  <Toggle v-model="form.overlay.minimap.chests" :label="t('標示寶箱')" :disabled="!form.overlay.minimap.on" />
                </SettingRow>
                <SettingRow :title="t('標示小珠子')" :off="!form.overlay.minimap.on" toggle>
                  <Toggle v-model="form.overlay.minimap.orbs" :label="t('標示小珠子')" :disabled="!form.overlay.minimap.on" />
                </SettingRow>
              </template>

              <template v-else-if="tb.key === 'web'">
                <fieldset class="contents" :disabled="remote">
                  <SettingRow :title="t('啟用遠端檢視')" :hint="t('按側邊選單的「用手機開啟」取得連結。')" toggle>
                    <Toggle v-model="form.webEnabled" />
                  </SettingRow>
                  <SettingRow :title="t('連接埠')" :hint="t('Windows 防火牆詢問時請允許。')" :off="!form.webEnabled">
                    <input
                      v-model.number="form.webPort"
                      class="field"
                      w-20
                      text-right
                      font-mono
                      type="number"
                      min="1024"
                      max="65535"
                      :disabled="!form.webEnabled"
                      :aria-label="t('連接埠')"
                    />
                  </SettingRow>
                  <SettingRow
                    :title="t('管理模式')"
                    :hint="t('連結也能改設定，但遠端檢視、網路卡、封包記錄檔、擴充元件除外。')"
                    :off="!form.webEnabled"
                    toggle
                  >
                    <Toggle v-model="form.webAdmin" :disabled="!form.webEnabled" />
                  </SettingRow>
                  <SettingRow :title="t('檢視模式')" :hint="t('重新產生後，舊連結就會失效。')" :off="!form.webEnabled">
                    <code font-mono text-xs select-all>{{ form.webKey || '—' }}</code>
                    <button type="button" class="btn" :disabled="!form.webEnabled" @click="newKey('webKey')">
                      {{ t('重新產生') }}
                    </button>
                  </SettingRow>
                  <SettingRow :title="t('管理模式')" :off="!form.webEnabled || !form.webAdmin">
                    <code font-mono text-xs select-all>{{ form.webAdmin ? form.webAdminKey || '—' : '—' }}</code>
                    <button
                      type="button"
                      class="btn"
                      :disabled="!form.webEnabled || !form.webAdmin"
                      @click="newKey('webAdminKey')"
                    >
                      {{ t('重新產生') }}
                    </button>
                  </SettingRow>
                  <SettingRow :title="t('Tailscale 安全連線')" :hint="tailscaleHint" :off="!form.webEnabled">
                    <button
                      type="button"
                      class="btn"
                      :disabled="!form.webEnabled || (!tailscale && !form.webTailscale)"
                      @click="form.webTailscale = !form.webTailscale"
                    >
                      {{ form.webTailscale ? t('停用') : t('啟用') }}
                    </button>
                  </SettingRow>
                </fieldset>
              </template>

              <template v-else-if="tb.key === 'dev'">
                <fieldset class="contents" :disabled="remote">
                  <!-- Raw packets are kept by dev builds only. -->
                  <template v-if="dev">
                    <SettingRow :title="t('保存封包記錄檔')" :hint="t('封包記錄檔含帳號資料，請勿外流。')" toggle>
                      <Toggle v-model="form.saveCaptures" />
                    </SettingRow>
                    <SettingRow :title="t('封包記錄檔保留')" :off="!form.saveCaptures">
                      <Select
                        v-model="form.captureLimitBy"
                        :options="LIMIT_BY"
                        :label="t('封包記錄檔保留方式')"
                        :disabled="!form.saveCaptures"
                        w-32
                      />
                      <NumberField
                        v-if="form.captureLimitBy === 'days'"
                        v-model="form.captureDays"
                        :unit="t('天')"
                        :min="1"
                        :max="365"
                        :label="t('保留天數')"
                        :disabled="!form.saveCaptures"
                      />
                      <NumberField
                        v-else
                        v-model="form.captureCount"
                        :unit="t('份')"
                        :min="1"
                        :max="10000"
                        :label="t('保留份數')"
                        :disabled="!form.saveCaptures"
                      />
                    </SettingRow>
                    <SettingRow
                      :title="t('封包記錄檔存放位置')"
                      :hint="t('留空用預設資料夾。超出保留的 .pcap 會被刪除，請用專用資料夾。')"
                      :off="!form.saveCaptures"
                      below
                    >
                      <input
                        v-model="form.captureDir"
                        class="field"
                        w-80
                        max-sm:basis-full
                        font-mono
                        type="text"
                        spellcheck="false"
                        :placeholder="t('（預設）')"
                        :disabled="!form.saveCaptures"
                        :aria-label="t('封包記錄檔存放位置')"
                      />
                    </SettingRow>
                  </template>
                  <SettingRow v-if="dev || hasCaptures" :title="t('封包記錄檔資料夾')">
                    <button type="button" class="btn" @click="openCaptures">{{ t('開啟') }}</button>
                  </SettingRow>
                  <!-- Dev builds only. -->
                  <SettingRow
                    v-if="dev"
                    :title="t('重播封包記錄檔')"
                    :hint="
                      replayMsg ||
                      (dev.dataDir
                        ? t('資料存在 {dir}。', { dir: dev.dataDir })
                        : t('需以 MMK_DATA_DIR 指定獨立資料夾才能重播。'))
                    "
                    :error="replayFailed"
                    below
                  >
                    <Select
                      v-model="recording"
                      :options="recordingOptions"
                      :label="t('封包記錄檔')"
                      :disabled="!recordingOptions.length"
                      w-56
                      max-sm:basis-full
                    />
                    <Select v-model="speed" :options="SPEEDS" :label="t('速度')" w-20 />
                    <button type="button" class="btn" :disabled="!recording" @click="replay(recording)">
                      <Icon name="play" :size="12" />{{ t('重播') }}
                    </button>
                    <button type="button" class="btn" @click="replay(null)">
                      <Icon name="stop" :size="12" />{{ t('停止') }}
                    </button>
                  </SettingRow>
                </fieldset>
              </template>

              <template v-else-if="tb.key === 'about'">
                <BuildRows />
                <fieldset class="contents" :disabled="remote">
                  <SettingRow :title="t('更新')" :hint="updateText" live :error="!!update.error && !update.installing">
                    <button
                      v-if="update.latest"
                      type="button"
                      class="btn-primary"
                      :disabled="update.installing || update.reopen"
                      @click="update.install()"
                    >
                      {{ t('更新並重新啟動') }}
                    </button>
                    <button v-else type="button" class="btn" :disabled="update.checking" @click="update.check()">
                      {{ t('檢查更新') }}
                    </button>
                  </SettingRow>
                </fieldset>
              </template>
            </div>
          </TabsContent>
        </template>
      </div>

      <footer flex items-center justify-end gap-2 px-6 py-2 bg-panel border-t border-line max-sm:px-3>
        <!-- With the admin key: back to this device's own settings. -->
        <ModeSwitch v-if="remote && app.admin" />
        <p v-if="error" role="alert" flex-1 min-w-0 text-xs text-bad wrap-anywhere>{{ error }}</p>
        <p v-else role="status" flex-1 min-w-0 text-xs text-good text-right>{{ saved ? t('已儲存') : '' }}</p>
        <button type="button" class="btn" min-w-20 @click="back">{{ t('關閉') }}</button>
        <button type="submit" class="btn-primary" min-w-20 :disabled="!form || (remote && !app.admin)">
          {{ t('儲存') }}
        </button>
      </footer>
    </form>
    <Modal v-model:open="picking" :title="t('選擇網路卡')" :description="t('選擇擷取封包用的網路卡。')">
      <p text-xs text-muted wrap-anywhere>{{ msg() }}</p>
      <ul grid max-h-80 overflow-auto rounded-lg border border-line divide-y divide-line>
        <li v-for="o in deviceOptions" :key="o.value">
          <button
            type="button"
            :aria-pressed="form?.device === o.value"
            flex
            items-center
            gap-2
            w-full
            px-3
            py-2
            text-left
            cursor-pointer
            class="hover:bg-raised"
            :class="form?.device === o.value ? 'text-accent' : ''"
            @click="pick(o.value)"
          >
            <span flex-1 min-w-0 wrap-anywhere>{{ o.text }}</span>
            <Icon v-if="form?.device === o.value" name="check" :size="12" />
          </button>
        </li>
      </ul>
      <template #actions>
        <button type="button" class="btn" @click="detect">{{ t('測試') }}</button>
        <button type="button" class="btn" @click="picking = false">{{ t('關閉') }}</button>
      </template>
    </Modal>
  </TabsRoot>
</template>
