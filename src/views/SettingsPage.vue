<script setup lang="ts">
// Settings, one page in tabs so nothing scrolls. Saving stays on the page, in the same tab, and says so.
// The form starts as a copy of the app's settings: their defaults live in the app only (src-tauri/src/lib.rs).
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import BuildRows from '@/components/BuildRows.vue'
import ModeSwitch from '@/components/ModeSwitch.vue'
import SettingsShell from '@/components/SettingsShell.vue'
import Modal from '@/components/ui/Modal.vue'
import MoneyChoices from '@/components/MoneyChoices.vue'
import SettingRow from '@/components/SettingRow.vue'
import Icon from '@/components/Icon.vue'
import NumberField from '@/components/ui/NumberField.vue'
import ChannelButtons from '@/components/ChannelButtons.vue'
import Select from '@/components/ui/Select.vue'
import Toggle from '@/components/ui/Toggle.vue'
import { api, readOnly } from '@/lib/backend'
import { RESTARTS_CAPTURE, type DevReplayInfo, type RegionInfo } from '@/types'
import type { Units } from '@/lib/format'
import { useWide } from '@/lib/media'
import { useQueryTab, type SettingsTab } from '@/lib/settingsTabs'
import { useExtensions } from '@/lib/extensions'
import ExtensionSettings from '@/components/ExtensionSettings.vue'
import { useAppStore } from '@/stores/app'
import { useMeterStore } from '@/stores/meter'
import { usePrefsStore } from '@/stores/prefs'
import { useUpdateStore } from '@/stores/update'
import { CHANNEL_NAMES, channelNames, clockOf, deviceId, minutesOf } from '@/lib/notify'
import type { Channel, Config, DeviceInfo, Fps } from '@/types'
import { host, N, t, type LangPref } from '@/lib/i18n'
import { useLanguage } from '@/lib/language'
import { report } from '@/lib/report'
import { changed } from '@/lib/changed'

const app = useAppStore()
const meter = useMeterStore()
const prefs = usePrefsStore()
const update = useUpdateStore()
// Room for the places' names beside their icons (else the icons alone, with the legend above the rows).
const wide = useWide()
/** Opened from another device, where the host allows it: the host's settings that are safe to change from there.
 * What could lock the viewer out is not shown, and the app refuses it too (`Config::for_remote`); the display
 * preferences are the viewer's own page's. */
const remote = readOnly()

const TABS: readonly SettingsTab[] = [
  { key: 'capture', text: N('settings.tab.capture'), title: N('settings.capture.title') },
  { key: 'display', text: N('common.display'), title: N('common.display') },
  { key: 'combat', text: N('common.combat'), title: N('common.combat') },
  { key: 'progress', text: N('common.progress'), title: N('common.progress') },
  { key: 'character', text: N('common.character'), title: N('common.character') },
  { key: 'notify', text: N('common.notifications'), title: N('common.notifications') },
  { key: 'overlay', text: N('settings.overlay.title'), title: N('settings.overlay.title') },
  { key: 'web', text: N('settings.tab.remote'), title: N('settings.tab.remote') },
  { key: 'ext', text: N('common.extensionComponents'), title: N('common.extensionComponents') },
  { key: 'dev', text: N('settings.general.dev'), title: N('settings.general.devOnly') },
  { key: 'about', text: N('common.about'), title: N('common.aboutMmk') },
]
/** Tabs a viewer sees but cannot change: the app refuses it too (`Config::for_remote`). */
const HOST_ONLY: string[] = ['web', 'ext', 'dev', 'about']
const tab = useQueryTab(TABS, 'capture')
/** The dev tab is open to all (the settings in it are off until turned on). */
const tabs = computed(() => TABS.filter((x) => x.key !== 'overlay' || !remote))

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
  if (!tailscale.value && !form.value?.webTailscale) return t('settings.remote.tailscaleMissing')
  return t('settings.remote.httpsNeeded')
})

// The app looks for updates at start and every few hours; again here if no look has got through yet.
watch(tab, (now) => {
  if (now !== 'about') return
  if (!update.checked) void update.check()
})
/** Where the update stands, under 更新. */
const updateText = computed(() => {
  if (update.reopen) return t('settings.update.done', { v: update.latest ?? '' })
  if (update.installing)
    return update.progress === null
      ? t('settings.update.downloading')
      : t('settings.update.progress', { n: Math.round(update.progress * 100) })
  if (update.error) return host(update.error)
  if (update.checking) return t('settings.update.checking')
  if (update.latest) return t('settings.update.available', { v: update.latest })
  return update.checked ? t('settings.update.upToDate') : ''
})

/** The game's services: which one MMK follows this run, and which clients run. */
const region = ref<RegionInfo | null>(null)
const regionName = (x: string) => (x === 'tw' ? t('common.regionTw') : x === 'jp' ? t('common.regionJp') : x)
const REGIONS = computed(() => [
  { value: 'auto', text: t('settings.general.auto') },
  { value: 'tw', text: t('common.regionTw') },
  { value: 'jp', text: t('common.regionJp') },
])
/** Under 遊戲版本. */
const regionHint = computed(() => {
  const r = region.value
  if (!r) return t('settings.general.regionAutoHint')
  const running = r.running.length
    ? t('settings.general.regionRunning', { names: r.running.map(regionName).join(t('common.listSeparator')) })
    : ''
  const change =
    form.value && form.value.region !== r.setting
      ? t('settings.general.regionRestartAfterSave')
      : t('settings.general.regionRestartOnSwitch')
  return t('settings.general.regionFollowing', {
    name: regionName(r.active),
    running,
    change,
  })
})

const HINT = N('settings.capture.nicDetectHint')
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
/** Said in place of the tabs: a viewer without the admin key may not change them; else the form until it is loaded. */
const instead = computed(() => {
  if (remote && app.config && !app.admin) return t('settings.general.adminOnly')
  return form.value ? undefined : t('settings.general.loading')
})
/** The settings the form was filled from: what is saved is what differs from them (another page's changes stay). */
let filledFrom: Config | null = null
/** The extensions found at start (none while they were off). */
const extensions = useExtensions()

function fill(c: Config) {
  filledFrom = JSON.parse(JSON.stringify(c)) as Config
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
  msg.value = () => t('settings.capture.detecting')
  try {
    const found = await api.detectDevices()
    const names = found.map((d) => d.description).join(t('common.listSeparator'))
    msg.value = found.length ? () => t('settings.capture.traffic', { names }) : () => t('settings.capture.noTraffic')
  } catch (e) {
    msg.value = () => host(e)
  }
}

/** A number typed in the form; what was saved before when the field is empty or zero. */
const or = (v: unknown, prev: number) => Number(v) || prev
const atLeast1 = (v: unknown, prev: number) => Math.max(1, Math.round(or(v, prev)))

/** The app's settings as saving the form `f` keeps them (the app's settings now: `c`). */
function toSave(f: Form, c: Config): Config {
  const { showPets, smoothSecs, units, foldPets, hideSmall, hideMembershipMissions, ...cfg } = f
  const base = filledFrom ?? c
  const picked = cfg.device || null
  return {
    ...cfg,
    // Kept at once, not with the form (the side menu changes it too).
    language: readOnly() ? cfg.language : c.language,
    // None picked: the adapter found last stays (detected again when the game starts); a viewer is not shown it
    // and leaves it as it is.
    device: picked ?? (base.deviceManual ? null : base.device),
    deviceManual: readOnly() ? base.deviceManual : !!picked,
    deviceDescription: picked
      ? devices.value.find((d) => d.name === picked)?.description || null
      : base.deviceManual
        ? null
        : base.deviceDescription,
    port: or(cfg.port, c.port),
    idleSecs: or(cfg.idleSecs, c.idleSecs),
    chartActors: Math.min(32, atLeast1(cfg.chartActors, c.chartActors)),
    historyDays: atLeast1(cfg.historyDays, c.historyDays),
    recordFields: !!cfg.recordFields,
    captureDays: atLeast1(cfg.captureDays, c.captureDays),
    captureCount: atLeast1(cfg.captureCount, c.captureCount),
    captureDir: (cfg.captureDir ?? '').trim(),
    webPort: Math.min(65535, Math.max(1024, Math.round(or(cfg.webPort, c.webPort)))),
  }
}

/** Saving now starts capture again (a setting of what is captured changed): said beside the button before saving. */
const restartsCapture = computed(() => {
  const f = form.value
  const c = app.config
  if (!f || !c || !filledFrom) return false
  const sent = changed(filledFrom, toSave(f, c))
  return RESTARTS_CAPTURE.some((k) => k in sent)
})

async function save() {
  const f = form.value
  const c = app.config
  if (!f || !c) return
  const { showPets, smoothSecs, units, foldPets, hideSmall, hideMembershipMissions } = f
  const next = toSave(f, c)
  const restep = f.chartStep !== c.chartStep || next.chartActors !== c.chartActors
  error.value = ''
  try {
    await prefs.setPrefs({ showPets, smoothSecs, units, foldPets, hideSmall, hideMembershipMissions })
    await app.saveConfig(next, filledFrom)
    if (restep) await meter.refresh()
  } catch (e) {
    error.value = t('settings.general.saveFailed', { e: host(e) })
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
    error.value = t('settings.packets.openFailed', { e: host(e) })
  }
}

async function openExtensions() {
  error.value = ''
  try {
    await api.extOpenDir()
  } catch (e) {
    error.value = t('settings.extensions.openFailed', { e: host(e) })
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
  { value: '', text: t('settings.capture.nicAuto') },
  ...devices.value.map((d) => ({ value: d.name, text: d.description || d.name })),
])
const STEPS = computed(() =>
  [1, 0.5, 0.25, 0.2, 0.1].map((s) => ({ value: s, text: t('settings.fights.stepOption', { n: s }) })),
)
const SMOOTH = computed(() => [...[0.25, 0.5, 1, 3, 5].map((n) => ({ value: n, text: t('common.secondsN', { n }) }))])
/** The panels' rates, every one the type has (one it gains fails to compile here until listed). */
const FPS = computed(() =>
  (Object.keys({ '10': 0, '15': 0, '30': 0, '60': 0 } satisfies Record<Fps, 0>) as Fps[]).map((n) => ({
    value: n,
    text: t('settings.overlay.fpsOption', { n }),
  })),
)
const UNITS = computed<{ value: Units; text: string }[]>(() => [
  { value: 'cjk', text: t('common.cjkUnits') },
  { value: 'en', text: t('common.enUnits') },
])
const CLOSE_ACTIONS = computed(() => [
  { value: 'tray' as const, text: t('settings.general.closeToTray') },
  { value: 'exit' as const, text: t('settings.general.closeQuit') },
])
const LIMIT_BY = computed(() => [
  { value: 'days' as const, text: t('settings.packets.keepDays') },
  { value: 'count' as const, text: t('settings.packets.keepFiles') },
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
  { key: 'altering', title: N('common.processingEach') },
  { key: 'alteringAll', title: N('common.processingAll') },
  { key: 'daily', title: N('common.dailyMissionsUnfinished') },
  { key: 'weekly', title: N('common.weeklyMissionsUnfinished') },
  { key: 'barter', title: N('common.barterRestock') },
  { key: 'quest', title: N('common.questEndingSoon') },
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
  { value: 'app' as Channel, text: t(CHANNEL_NAMES.app), icon: 'window' as const },
  { value: 'remote' as Channel, text: t(CHANNEL_NAMES.remote), icon: 'globe' as const },
  { value: 'native' as Channel, text: t(CHANNEL_NAMES.native), icon: 'desktop' as const },
  {
    value: 'push' as Channel,
    text: t(CHANNEL_NAMES.push),
    icon: 'phone' as const,
    note: pushDevices.value ? undefined : t('settings.notify.noPhone'),
  },
  { value: 'overlay' as Channel, text: t(CHANNEL_NAMES.overlay), icon: 'pin' as const },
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
      .catch(report('pushStatus')),
  { immediate: true },
)
const tried = ref(false)
async function tryNotice() {
  try {
    const failed = await api.notifyTry(chosenChannels.value)
    // Not delivered everywhere: which, in the status bar (the app's log has why), and "sent" is not shown.
    if (failed.length) throw new Error(t('notify.notDeliveredTo', { channels: channelNames(failed) }))
  } catch (e) {
    // Not sent: said in the status bar, and "sent" is not shown.
    return report('notifyTry', { show: true })(e)
  }
  tried.value = true
  setTimeout(() => (tried.value = false), 3000)
}

// Saving packets, replaying a recording in place of capturing, deadlock detection: settings, each of which an
// environment variable can hold (ADR 0003).
/** What can be replayed, and the settings an environment variable holds; null until the host has answered. */
const dev = ref<DevReplayInfo | null>(null)
/** The setting `key` is held by an environment variable: its hint says which and how, and the switch shows that. */
const forcedBy = (key: keyof Config) => dev.value?.forced.find((f) => f.key === key)
const forcedHint = (key: keyof Config, hint: string) => {
  const f = forcedBy(key)
  return f ? t(f.value ? 'settings.dev.forcedOn' : 'settings.dev.forcedOff', { var: f.var }) : hint
}
/** What the switch of `key` shows: the variable's value where one holds it, else the form's. */
const flag = (key: 'saveCaptures' | 'replayEnabled' | 'deadlockDetection' | 'webviewDebugging' | 'logToStderr') => forcedBy(key)?.value ?? form.value?.[key]
const recording = ref('')
const speed = ref(1)
const SPEEDS = [1, 2, 4, 8, 16].map((s) => ({ value: s, text: t('common.times', { n: s }) }))
// A name in both folders is marked with the one it is in.
const recordingOptions = computed(() => {
  const list = dev.value?.recordings ?? []
  const twice = new Set(list.filter((r, i) => list.findIndex((o) => o.name === r.name) !== i).map((r) => r.name))
  const dir = dev.value?.dataDir
  return list.map((r) => {
    const where = twice.has(r.name)
      ? dir && r.path.startsWith(dir)
        ? t('settings.packets.thisRunFolder')
        : t('settings.packets.usualFolder')
      : ''
    return {
      value: r.path,
      text: t('settings.packets.fileOption', { name: r.name, mb: (r.bytes / 1048576).toFixed(1), where }),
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
    replayMsg.value = path ? t('settings.packets.replayStarted') : t('settings.packets.backCapturing')
  } catch (e) {
    replayMsg.value = host(e)
    replayFailed.value = true
  }
}

onMounted(async () => {
  api
    .regionInfo()
    .then((r) => (region.value = r))
    .catch(report('regionInfo'))
  api
    .devRecordings()
    .then((d) => {
      dev.value = d
      recording.value = d.recordings[0]?.path ?? ''
    })
    .catch(report('devRecordings'))
  if (remote) return
  devices.value = await api.listDevices().catch((e) => {
    msg.value = () => host(e)
    return []
  })
})
</script>

<template>
  <SettingsShell v-model:tab="tab" :tabs="tabs" :form="form" :instead="instead" @submit="save">
    <template #intro="{ tab: tb }">
      <p v-if="remote && HOST_ONLY.includes(tb.key)" mb-2 text-xs text-muted>
        {{ t('settings.general.hostOnly') }}
      </p>
    </template>
    <template #default="{ tab: tb, form }">
      <template v-if="tb.key === 'capture'">
        <SettingRow :title="t('settings.general.region')" :hint="regionHint">
          <Select v-model="form.region" :options="REGIONS" :label="t('settings.general.region')" w-40 />
        </SettingRow>
        <SettingRow :title="t('settings.capture.nic')" :hint="remote ? '' : deviceName" one-line>
          <button type="button" class="btn" :disabled="remote" @click="picking = true">
            {{ t('settings.capture.nicChoose') }}
          </button>
        </SettingRow>
        <SettingRow :title="t('settings.general.serverPort')">
          <input
            v-model.number="form.port"
            class="field"
            w-20
            text-right
            font-mono
            type="number"
            min="1"
            max="65535"
            :aria-label="t('settings.general.serverPort')"
          />
        </SettingRow>
      </template>

      <template v-else-if="tb.key === 'display'">
        <SettingRow :title="t('settings.general.language')" :hint="t('settings.general.languageHint')">
          <Select
            v-model="language"
            :options="LANG_OPTIONS"
            :label="t('settings.general.language')"
            min-w-40
            w-max
            max-w-full
          />
        </SettingRow>
        <SettingRow :title="t('settings.general.units')">
          <Select v-model="form.units" :options="UNITS" :label="t('settings.general.units')" w-40 />
        </SettingRow>
        <SettingRow :title="t('settings.general.limitRate')" :hint="t('settings.general.limitRateHint')" toggle>
          <Toggle v-model="form.throttleUi" />
        </SettingRow>
        <SettingRow :title="t('settings.general.gpu')" :hint="t('settings.general.restartHint')" toggle>
          <Toggle v-model="form.gpuAcceleration" />
        </SettingRow>
        <SettingRow :title="t('settings.general.onClose')" :hint="t('settings.general.onCloseHint')">
          <Select v-model="form.closeAction" :options="CLOSE_ACTIONS" :label="t('settings.general.onClose')" w-40 />
        </SettingRow>
        <SettingRow :title="t('settings.general.startInTray')" toggle>
          <Toggle v-model="form.startInTray" />
        </SettingRow>
      </template>

      <template v-else-if="tb.key === 'combat'">
        <SettingRow :title="t('settings.fights.split')" :hint="t('settings.fights.splitHint')">
          <NumberField
            v-model="form.idleSecs"
            :unit="t('settings.fights.unitSeconds')"
            :min="1"
            :max="600"
            :label="t('settings.fights.split')"
          />
        </SettingRow>
        <SettingRow :title="t('settings.fights.keep')">
          <NumberField
            v-model="form.historyDays"
            :unit="t('settings.fights.unitDays')"
            :min="1"
            :max="3650"
            :label="t('settings.fights.keep')"
          />
        </SettingRow>
        <SettingRow :title="t('settings.fights.recordField')" :hint="t('settings.fights.recordFieldHint')" toggle>
          <Toggle v-model="form.recordFields" />
        </SettingRow>
        <SettingRow :title="t('settings.fights.showPets')" toggle>
          <Toggle v-model="form.showPets" />
        </SettingRow>
        <SettingRow :title="t('settings.fights.mergeSummons')" toggle>
          <Toggle v-model="form.foldPets" />
        </SettingRow>
        <SettingRow :title="t('common.hideUnder1')" :hint="t('common.rosterHideNote')" toggle>
          <Toggle v-model="form.hideSmall" />
        </SettingRow>
        <SettingRow :title="t('settings.fights.chartActors')" :hint="t('settings.fights.chartActorsHint')">
          <NumberField
            v-model="form.chartActors"
            :unit="t('settings.fights.unitPlayers')"
            :min="1"
            :max="32"
            :label="t('settings.fights.chartActors')"
          />
        </SettingRow>
        <SettingRow :title="t('settings.fights.chartStep')" :hint="t('settings.fights.chartStepHint')">
          <Select v-model="form.chartStep" :options="STEPS" :label="t('settings.fights.chartStep')" w-40 />
        </SettingRow>
        <SettingRow :title="t('settings.fights.smoothing')" :hint="t('common.notFinerThanDps')">
          <Select v-model="form.smoothSecs" :options="SMOOTH" :label="t('settings.fights.smoothing')" w-40 />
        </SettingRow>
      </template>

      <template v-else-if="tb.key === 'progress'">
        <SettingRow :title="t('settings.progress.hideMembership')" toggle>
          <Toggle v-model="form.hideMembershipMissions" />
        </SettingRow>
      </template>

      <template v-else-if="tb.key === 'character'">
        <SettingRow :title="t('common.walletOnCharacterPage')" below>
          <MoneyChoices grow />
        </SettingRow>
      </template>

      <template v-else-if="tb.key === 'notify'">
        <SettingRow :title="t('settings.notify.enable')" toggle>
          <Toggle v-model="form.notify.enabled" :label="t('settings.notify.enable')" />
        </SettingRow>
        <SettingRow v-if="!wide" :title="t('settings.notify.where')" :off="!form.notify.enabled" below>
          <span v-for="c in CHANNELS" :key="c.value" flex items-center gap-1.5 text-sm text-muted
            ><Icon :name="c.icon" :size="16" />{{ c.text }}</span
          >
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
            :unit="t('settings.notify.unitMinutes')"
            :min="0"
            :max="10080"
            :label="t('settings.notify.minutesAhead', { name: t(r.title) })"
            :disabled="!form.notify[r.key].channels.length"
          />
          <ChannelButtons
            v-model="form.notify[r.key].channels"
            :options="CHANNELS"
            :label="t('settings.notify.whereFor', { name: t(r.title) })"
            :text="wide"
            :disabled="!form.notify.enabled"
            :class="wide ? '' : 'ml-auto'"
          />
        </SettingRow>
        <SettingRow
          :title="t('settings.notify.channelPush')"
          :hint="t('settings.notify.pushHint', { n: pushDevices })"
        />
        <SettingRow
          :title="t('settings.notify.quiet')"
          :hint="t('settings.notify.quietHint')"
          :off="!form.notify.enabled"
          wrap
        >
          <input
            v-model="quietFrom"
            class="field"
            w-34
            font-mono
            type="time"
            :aria-label="t('settings.notify.quietStart')"
            :disabled="!form.notify.quiet.on"
          />
          <span text-muted>–</span>
          <input
            v-model="quietTo"
            class="field"
            w-34
            font-mono
            type="time"
            :aria-label="t('settings.notify.quietEnd')"
            :disabled="!form.notify.quiet.on"
          />
          <Toggle v-model="form.notify.quiet.on" :label="t('settings.notify.quiet')" />
        </SettingRow>
        <SettingRow :title="t('settings.notify.testTitle')" :off="!form.notify.enabled || !chosenChannels.length" wrap>
          <span v-if="tried" text-xs text-muted role="status">{{ t('settings.notify.sent') }}</span>
          <button
            type="button"
            class="btn"
            :disabled="!form.notify.enabled || !chosenChannels.length"
            @click="tryNotice"
          >
            {{ t('settings.notify.test') }}
          </button>
        </SettingRow>
      </template>

      <template v-else-if="tb.key === 'ext'">
        <fieldset class="contents" :disabled="remote">
          <SettingRow :title="t('settings.extensions.load')" :hint="t('settings.extensions.loadHint')" toggle>
            <Toggle v-model="form.extensions" />
          </SettingRow>
          <SettingRow v-if="!remote" :title="t('settings.extensions.folder')">
            <button type="button" class="btn" @click="openExtensions">{{ t('settings.general.open') }}</button>
          </SettingRow>
          <ExtensionSettings
            v-if="extensions.length"
            v-model:off="form.extensionsOff"
            v-model:order="form.extensionOrder"
            :list="extensions"
            @removed="(id) => (extensions = extensions.filter((e) => e.id !== id))"
          />
          <p v-else-if="app.config?.extensions" class="empty">{{ t('settings.extensions.empty') }}</p>
        </fieldset>
      </template>

      <template v-else-if="tb.key === 'overlay'">
        <SettingRow :title="t('settings.overlay.fps')" :hint="t('settings.overlay.fpsHint')">
          <Select v-model="form.overlay.fps" :options="FPS" :label="t('settings.overlay.fps')" w-40 />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.mouseHook')" :hint="t('settings.overlay.mouseHookHint')" toggle>
          <Toggle v-model="form.overlay.mouseHook" :label="t('settings.overlay.mouseHook')" />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.noticePosition')">
          <button type="button" class="btn" @click="api.overlayEdit('notice')">
            {{ t('settings.notify.overlayAdjust') }}
          </button>
        </SettingRow>
        <SettingRow :title="t('settings.overlay.noticeDuration')">
          <NumberField
            v-model="form.overlay.noticeSecs"
            :unit="t('settings.fights.unitSeconds')"
            :min="0"
            :max="300"
            :label="t('settings.overlay.noticeDuration')"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.noticeSize')">
          <NumberField
            v-model="form.overlay.notice.scale"
            unit="%"
            :min="50"
            :max="300"
            :label="t('settings.overlay.noticeSize')"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.meter')" :hint="t('settings.overlay.meterHint')" toggle>
          <Toggle v-model="form.overlay.meter.on" :label="t('settings.overlay.meter')" />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.meterPosition')" :off="!form.overlay.meter.on">
          <button type="button" class="btn" :disabled="!form.overlay.meter.on" @click="api.overlayEdit('meter')">
            {{ t('settings.notify.overlayAdjust') }}
          </button>
        </SettingRow>
        <SettingRow :title="t('settings.overlay.meterSize')" :off="!form.overlay.meter.on">
          <NumberField
            v-model="form.overlay.meter.frame.scale"
            unit="%"
            :min="50"
            :max="300"
            :label="t('settings.overlay.meterSize')"
            :disabled="!form.overlay.meter.on"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.meterRows')" :off="!form.overlay.meter.on">
          <NumberField
            v-model="form.overlay.meter.rows"
            unit=""
            :min="1"
            :max="10"
            :label="t('settings.overlay.meterRows')"
            :disabled="!form.overlay.meter.on"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.meterOpacity')" :off="!form.overlay.meter.on">
          <NumberField
            v-model="form.overlay.meter.opacity"
            unit="%"
            :min="30"
            :max="100"
            :label="t('settings.overlay.meterOpacity')"
            :disabled="!form.overlay.meter.on"
          />
        </SettingRow>
        <SettingRow
          :title="t('settings.overlay.meterCombatOnly')"
          :hint="t('settings.overlay.meterCombatOnlyHint')"
          :off="!form.overlay.meter.on"
          toggle
        >
          <Toggle
            v-model="form.overlay.meter.combatOnly"
            :label="t('settings.overlay.meterCombatOnly')"
            :disabled="!form.overlay.meter.on"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.altering')" :hint="t('settings.overlay.alteringHint')" toggle>
          <Toggle v-model="form.overlay.altering.on" :label="t('settings.overlay.altering')" />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.alteringPosition')" :off="!form.overlay.altering.on">
          <button type="button" class="btn" :disabled="!form.overlay.altering.on" @click="api.overlayEdit('altering')">
            {{ t('settings.notify.overlayAdjust') }}
          </button>
        </SettingRow>
        <SettingRow :title="t('settings.overlay.alteringSize')" :off="!form.overlay.altering.on">
          <NumberField
            v-model="form.overlay.altering.frame.scale"
            unit="%"
            :min="50"
            :max="300"
            :label="t('settings.overlay.alteringSize')"
            :disabled="!form.overlay.altering.on"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.minimap')" :hint="t('settings.overlay.minimapHint')" toggle>
          <Toggle v-model="form.overlay.minimap.on" :label="t('settings.overlay.minimap')" />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.minimapPosition')" :off="!form.overlay.minimap.on">
          <button type="button" class="btn" :disabled="!form.overlay.minimap.on" @click="api.overlayEdit('minimap')">
            {{ t('settings.notify.overlayAdjust') }}
          </button>
        </SettingRow>
        <SettingRow :title="t('settings.overlay.minimapSize')" :off="!form.overlay.minimap.on">
          <NumberField
            v-model="form.overlay.minimap.frame.scale"
            unit="%"
            :min="50"
            :max="300"
            :label="t('settings.overlay.minimapSize')"
            :disabled="!form.overlay.minimap.on"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.minimapRange')" :off="!form.overlay.minimap.on">
          <NumberField
            v-model="form.overlay.minimap.radius"
            unit="m"
            :min="10"
            :max="100"
            :label="t('settings.overlay.minimapRange')"
            :disabled="!form.overlay.minimap.on"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.markParty')" :off="!form.overlay.minimap.on" toggle>
          <Toggle
            v-model="form.overlay.minimap.party"
            :label="t('settings.overlay.markParty')"
            :disabled="!form.overlay.minimap.on"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.markChests')" :off="!form.overlay.minimap.on" toggle>
          <Toggle
            v-model="form.overlay.minimap.chests"
            :label="t('settings.overlay.markChests')"
            :disabled="!form.overlay.minimap.on"
          />
        </SettingRow>
        <SettingRow :title="t('settings.overlay.markQuestOrbs')" :off="!form.overlay.minimap.on" toggle>
          <Toggle
            v-model="form.overlay.minimap.orbs"
            :label="t('settings.overlay.markQuestOrbs')"
            :disabled="!form.overlay.minimap.on"
          />
        </SettingRow>
      </template>

      <template v-else-if="tb.key === 'web'">
        <fieldset class="contents" :disabled="remote">
          <SettingRow :title="t('settings.remote.enable')" :hint="t('settings.remote.enableHint')" toggle>
            <Toggle v-model="form.webEnabled" />
          </SettingRow>
          <SettingRow
            :title="t('settings.remote.port')"
            :hint="t('settings.remote.firewallHint')"
            :off="!form.webEnabled"
          >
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
              :aria-label="t('settings.remote.port')"
            />
          </SettingRow>
          <SettingRow
            :title="t('settings.remote.admin')"
            :hint="t('settings.remote.adminHint')"
            :off="!form.webEnabled"
            toggle
          >
            <Toggle v-model="form.webAdmin" :disabled="!form.webEnabled" />
          </SettingRow>
          <SettingRow :title="t('settings.remote.view')" :hint="t('settings.remote.viewHint')" :off="!form.webEnabled">
            <code font-mono text-xs select-all>{{ form.webKey || '—' }}</code>
            <button type="button" class="btn" :disabled="!form.webEnabled" @click="newKey('webKey')">
              {{ t('settings.remote.regenerate') }}
            </button>
          </SettingRow>
          <SettingRow :title="t('settings.remote.admin')" :off="!form.webEnabled || !form.webAdmin">
            <code font-mono text-xs select-all>{{ form.webAdmin ? form.webAdminKey || '—' : '—' }}</code>
            <button
              type="button"
              class="btn"
              :disabled="!form.webEnabled || !form.webAdmin"
              @click="newKey('webAdminKey')"
            >
              {{ t('settings.remote.regenerate') }}
            </button>
          </SettingRow>
          <SettingRow :title="t('settings.remote.tailscale')" :hint="tailscaleHint" :off="!form.webEnabled">
            <button
              type="button"
              class="btn"
              :disabled="!form.webEnabled || (!tailscale && !form.webTailscale)"
              @click="form.webTailscale = !form.webTailscale"
            >
              {{ form.webTailscale ? t('settings.remote.disable') : t('settings.remote.enableTailscale') }}
            </button>
          </SettingRow>
        </fieldset>
      </template>

      <template v-else-if="tb.key === 'dev'">
        <fieldset class="contents" :disabled="remote">
          <SettingRow
            :title="t('settings.packets.save')"
            :hint="forcedHint('saveCaptures', t('settings.packets.saveHint'))"
            toggle
          >
            <Toggle
              :model-value="flag('saveCaptures')"
              :disabled="!!forcedBy('saveCaptures')"
              :label="t('settings.packets.save')"
              @update:model-value="form.saveCaptures = $event ?? false"
            />
          </SettingRow>
          <SettingRow :title="t('settings.packets.keep')" :off="!flag('saveCaptures')">
            <Select
              v-model="form.captureLimitBy"
              :options="LIMIT_BY"
              :label="t('settings.packets.keepMode')"
              :disabled="!flag('saveCaptures')"
              w-32
            />
            <NumberField
              v-if="form.captureLimitBy === 'days'"
              v-model="form.captureDays"
              :unit="t('settings.fights.unitDays')"
              :min="1"
              :max="365"
              :label="t('settings.packets.days')"
              :disabled="!flag('saveCaptures')"
            />
            <NumberField
              v-else
              v-model="form.captureCount"
              :unit="t('settings.packets.unitFiles')"
              :min="1"
              :max="10000"
              :label="t('settings.packets.files')"
              :disabled="!flag('saveCaptures')"
            />
          </SettingRow>
          <SettingRow
            :title="t('settings.packets.location')"
            :hint="t('settings.packets.locationHint')"
            :off="!flag('saveCaptures')"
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
              :placeholder="t('settings.packets.defaultPlaceholder')"
              :disabled="!flag('saveCaptures')"
              :aria-label="t('settings.packets.location')"
            />
          </SettingRow>
          <SettingRow :title="t('settings.packets.folder')">
            <button type="button" class="btn" @click="openCaptures">{{ t('settings.general.open') }}</button>
          </SettingRow>
          <SettingRow
            :title="t('settings.dev.replayAllow')"
            :hint="forcedHint('replayEnabled', t('settings.dev.replayAllowHint'))"
            toggle
          >
            <Toggle
              :model-value="flag('replayEnabled')"
              :disabled="!!forcedBy('replayEnabled')"
              :label="t('settings.dev.replayAllow')"
              @update:model-value="form.replayEnabled = $event ?? false"
            />
          </SettingRow>
          <SettingRow
            v-if="dev && flag('replayEnabled')"
            :title="t('settings.packets.replay')"
            :hint="
              replayMsg ||
              (dev.dataDir ? t('settings.packets.dataDir', { dir: dev.dataDir }) : t('settings.packets.replayNeedsDir'))
            "
            :error="replayFailed"
            below
          >
            <Select
              v-model="recording"
              :options="recordingOptions"
              :label="t('settings.packets.log')"
              :disabled="!recordingOptions.length"
              w-56
              max-sm:basis-full
            />
            <Select v-model="speed" :options="SPEEDS" :label="t('settings.packets.speed')" w-20 />
            <button type="button" class="btn" :disabled="!recording" @click="replay(recording)">
              <Icon name="play" :size="12" />{{ t('settings.packets.replayStart') }}
            </button>
            <button type="button" class="btn" @click="replay(null)">
              <Icon name="stop" :size="12" />{{ t('settings.packets.replayStop') }}
            </button>
          </SettingRow>
          <SettingRow
            :title="t('settings.dev.deadlock')"
            :hint="forcedHint('deadlockDetection', t('settings.dev.deadlockHint'))"
            toggle
          >
            <Toggle
              :model-value="flag('deadlockDetection')"
              :disabled="!!forcedBy('deadlockDetection')"
              :label="t('settings.dev.deadlock')"
              @update:model-value="form.deadlockDetection = $event ?? false"
            />
          </SettingRow>
          <SettingRow
            :title="t('settings.dev.webview')"
            :hint="forcedHint('webviewDebugging', t('settings.dev.webviewHint'))"
            toggle
          >
            <Toggle
              :model-value="flag('webviewDebugging')"
              :disabled="!!forcedBy('webviewDebugging')"
              :label="t('settings.dev.webview')"
              @update:model-value="form.webviewDebugging = $event ?? false"
            />
          </SettingRow>
          <SettingRow
            :title="t('settings.dev.stderr')"
            :hint="forcedHint('logToStderr', t('settings.dev.stderrHint'))"
            toggle
          >
            <Toggle
              :model-value="flag('logToStderr')"
              :disabled="!!forcedBy('logToStderr')"
              :label="t('settings.dev.stderr')"
              @update:model-value="form.logToStderr = $event ?? false"
            />
          </SettingRow>
        </fieldset>
      </template>

      <template v-else-if="tb.key === 'about'">
        <BuildRows />
        <fieldset class="contents" :disabled="remote">
          <SettingRow
            :title="t('settings.update.title')"
            :hint="updateText"
            live
            :error="!!update.error && !update.installing"
          >
            <button
              v-if="update.latest"
              type="button"
              class="btn-primary"
              :disabled="update.installing || update.reopen"
              @click="update.install()"
            >
              {{ t('settings.update.install') }}
            </button>
            <button v-else type="button" class="btn" :disabled="update.checking" @click="update.check()">
              {{ t('settings.update.check') }}
            </button>
          </SettingRow>
        </fieldset>
      </template>
    </template>
    <template #footer>
      <!-- With the admin key: back to this device's own settings. -->
      <ModeSwitch v-if="remote && app.admin" />
      <p v-if="error" role="alert" flex-1 min-w-0 text-xs text-bad wrap-anywhere>{{ error }}</p>
      <p v-else-if="restartsCapture" role="status" flex-1 min-w-0 text-xs text-muted text-right>
        {{ t('settings.capture.restartsOnSave') }}
      </p>
      <p v-else role="status" flex-1 min-w-0 text-xs text-good text-right>{{ saved ? t('settings.general.saved') : '' }}</p>
    </template>
    <template #actions>
      <button type="submit" class="btn-primary" min-w-20 :disabled="!form || (remote && !app.admin)">
        {{ t('settings.general.save') }}
      </button>
    </template>
    <template #extra>
      <Modal
        v-model:open="picking"
        :title="t('settings.capture.nicChoose')"
        :description="t('settings.capture.nicChooseHint')"
      >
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
          <button type="button" class="btn" @click="detect">{{ t('settings.capture.nicTest') }}</button>
          <button type="button" class="btn" @click="picking = false">{{ t('common.close') }}</button>
        </template>
      </Modal>
    </template>
  </SettingsShell>
</template>
