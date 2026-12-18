<script setup lang="ts">
import { adapterText } from '../settings/adapter'
import Sharing from './Sharing.vue'
import {remote} from '../remote'
import { computed, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'
import RecordingLanguage from '../settings/RecordingLanguage.vue'
import { useCoreStore } from '../stores/core'
import CombatShell from '../combat/CombatShell.vue'
import { strings, type Locale } from '../combat/i18n'
import { desktopText, rebaseDesktop, time } from '../settings/desktop'
import { settingsClient, defaults, type Delivery, type DesktopStatus, type SettingsValues } from '../settings/client'
import { sameValues, useSettingsStore } from '../stores/settings'

const core = useCoreStore()
const settings = useSettingsStore()
const t = computed(() => strings[settings.locale])
const draft = ref<SettingsValues>({ desktop: { ...defaults }, locale: null, automatic: true, field: false })
const prefs = computed(() => draft.value.desktop)
const d = computed(() => desktopText[settings.locale])
const a = computed(() => adapterText[settings.locale])
const localLive = computed(() => !remote && core.liveMode)
const adapter = ref('')
const adapterBusy = ref<'loading' | 'testing'>()
const adapterResult = ref<'opened' | 'failed'>()
const adapterWriteError = ref(false)
const adapterDirty = computed(() => localLive.value && adapter.value !== core.preferredDevice)
const listed = computed(() => core.devices?.some(d => d.name === adapter.value))
let adapterRequest = 0

async function queryAdapter(test = false) {
  if (!localLive.value || adapterBusy.value || (test && !listed.value)) return
  const id = ++adapterRequest
  adapterResult.value = undefined
  adapterBusy.value = test ? 'testing' : 'loading'
  try {
    if (!test) await core.listDevices()
    else {
      const opened = await core.testDevice(adapter.value)
      if (id === adapterRequest) adapterResult.value = opened ? 'opened' : 'failed'
    }
  } finally {
    if (id === adapterRequest) adapterBusy.value = undefined
  }
}

watch(localLive, enabled => {
  ++adapterRequest
  adapterBusy.value = undefined
  adapter.value = enabled ? core.preferredDevice : ''
  if (enabled) void queryAdapter()
}, { immediate: true })

const channels = ['inApp', 'windows', 'onOverlay', 'mobile'] as const
const actual = ref<DesktopStatus>()
const testing = ref(false)
const delivery = ref<Delivery>()
const testError = ref(false)
const badTime = computed(() => prefs.value.start < 0 || prefs.value.end < 0 ||
  (prefs.value.quiet && prefs.value.start === prefs.value.end))

watch(() => settings.committed, (current, _, onCleanup) => {
  delivery.value = undefined
  testError.value = false
  actual.value = undefined
  if (remote || !current || current.blocked || !(current.values.desktop.tray || current.values.desktop.overlay)) return
  let active = true
  let timer: ReturnType<typeof setTimeout>
  onCleanup(() => { active = false; clearTimeout(timer) })
  async function refresh() {
    const result = await settingsClient.status().catch(() => undefined)
    if (!active) return
    actual.value = result
    timer = setTimeout(refresh, 1000)
  }
  void refresh()
}, { immediate: true })

async function sendTest() {
  if (locked.value || dirty.value || invalid.value.length) return
  testing.value = true
  testError.value = false
  delivery.value = undefined
  try {
    delivery.value = await settingsClient.test()
  } catch {
    testError.value = true
  } finally {
    testing.value = false
  }
}

function editTime(key: 'start' | 'end', event: Event) {
  const ms = (event.target as HTMLInputElement).valueAsNumber
  prefs.value[key] = Number.isFinite(ms) ? ms / 60000 : -1
  changed('desktop')
}

const confirmed = ref<(keyof SettingsValues)[]>([])
const applied = ref(false)
const invalid = computed(() => settings.committed?.invalid ?? [])
const dirty = computed(() => adapterDirty.value || settingsDirty.value)
const settingsDirty = computed(() => confirmed.value.length > 0 ||
  !!settings.committed && !sameValues(draft.value, settings.committed.values))
const busy = computed(() => settings.reading || settings.writing)
const locked = computed(() => testing.value || busy.value || settings.blocked || !!settings.pending)
const canApply = computed(() => !locked.value && !badTime.value && dirty.value &&
  (!adapterDirty.value || !adapter.value || (listed.value && !adapterBusy.value)) &&
  invalid.value.every(key => confirmed.value.includes(key)))
const status = computed(() => {
  if (settings.writing) return t.value.applying
  if (settings.reading) return t.value.loading
  if (dirty.value) return t.value.unsaved
  return applied.value ? t.value.applied : ''
})
const message = computed(() => {
  if (settings.pending) return t.value.unconfirmed
  if (settings.error) return t.value[settings.error]
  return invalid.value.length ? t.value.invalid : ''
})

function reset() {
  if (settings.committed) draft.value = { ...settings.committed.values, desktop: { ...settings.committed.values.desktop } }
  confirmed.value = []
}
// Automatic verification and manual reload both rebase only the user's
// edits. A concurrent single-setting write must survive a later retry.
watch(() => settings.committed, (current, previous) => {
  if (!current) return
  const edits = draft.value
  const before = previous?.values
  reset()
  if (!before) return
  draft.value.desktop = rebaseDesktop(before.desktop, edits.desktop, current.values.desktop)
  if (edits.locale !== before.locale) draft.value.locale = edits.locale
  if (edits.automatic !== before.automatic) draft.value.automatic = edits.automatic
  if (edits.field !== before.field) draft.value.field = edits.field
}, { immediate: true })

function clearWriteFailure() {
  if (settings.error === 'writeFailed' || settings.error === 'conflict') settings.error = null
}
let activePage = true
onUnmounted(() => {
  activePage = false
  clearWriteFailure()
})
void settings.init()

function changed(key: keyof SettingsValues) {
  applied.value = false
  delivery.value = undefined
  testError.value = false
  confirmed.value = confirmed.value.filter(k => k !== key)
  if (!dirty.value) clearWriteFailure()
}

const language = computed({
  get: () => draft.value.locale ?? settings.locale,
  set(locale: Locale) {
    // Reverting to the detected language must not pin it for future launches.
    draft.value.locale = locale === settings.locale ? settings.committed!.values.locale : locale
    changed('locale')
  },
})

function finishVerification() {
  // A manual verification can finish after the draft was discarded.
  if (!activePage || resolveLeave) return
  // Only the merged draft tells us whether there's anything left to retry.
  if (settings.error === 'writeFailed' && !dirty.value) settings.error = 'conflict'
  applied.value = !settings.error && !settings.pending
  if (applied.value) {
    reset()
    adapterWriteError.value = adapterDirty.value && !core.applyDevice(adapter.value)
    if (adapterWriteError.value) applied.value = false
  }
}

async function apply() {
  if (!canApply.value) return
  if (settingsDirty.value) await settings.apply(draft.value)
  else clearWriteFailure()
  finishVerification()
}

async function reload() {
  const checking = !!settings.pending
  await settings.reload()
  if (checking) finishVerification()
  else applied.value = false
}

const dialog = ref<HTMLDialogElement>()
let resolveLeave: ((leave: boolean) => void) | undefined
onBeforeRouteLeave(() => {
  if (settings.writing) return false
  if (!dirty.value) return true
  if (resolveLeave) return false
  return new Promise<boolean>(resolve => {
    resolveLeave = resolve
    dialog.value!.showModal()
  })
})
function decide(leave: boolean) {
  if (leave) adapter.value = core.preferredDevice
  dialog.value?.close()
  resolveLeave?.(leave)
  resolveLeave = undefined
}
</script>

<template>
  <CombatShell settings>
    <template #header><h1>{{ t.settings }}</h1></template>
    <section v-if="core.mode === 'recording'">
      <h2>{{ t.interface }}</h2>
      <RecordingLanguage />
    </section>
    <template v-else>
    <Sharing v-if="!remote"/><form @submit.prevent="apply">
      <div v-if="message" class="notice">
        <p role="alert">{{ message }}</p>
        <button class="reload" type="button" :disabled="busy" @click="reload">{{ t.reload }}</button>
      </div>
      <section>
        <h2>{{ t.interface }}</h2>
        <div class="row">
          <label for="language">{{ t.locale }}</label>
          <select id="language" v-model="language" :disabled="locked">
            <option value="zh-TW" lang="zh-TW">繁體中文</option>
            <option value="ja" lang="ja">日本語</option>
            <option value="en" lang="en">English</option>
          </select>
        </div>
      </section>
      <section>
        <h2>{{ t.recording }}</h2>
        <button v-for="key in ['automatic', 'field'] as const" :key="key" type="button"
                class="row" :class="key" role="switch" :aria-checked="draft[key]" :aria-label="t[key]"
                :disabled="locked || (key === 'field' && !draft.automatic)"
                @click="draft[key] = !draft[key]; changed(key)">
          <span>{{ t[key] }}</span>
          <span class="state" aria-hidden="true">{{ draft[key] ? t.on : t.off }}<i/></span>
        </button>
        <p class="hint">{{ t.recordHint }}</p>
      </section>
      <section v-if="localLive" class="adapter">
        <h2><label for="adapter">{{ a.title }}</label></h2>
        <div class="row">
          <select id="adapter" v-model="adapter" :disabled="locked || !!adapterBusy"
                  @change="adapterResult = undefined; adapterWriteError = false; applied = false">
            <option value="">{{ a.auto }}</option>
            <option v-if="adapter && !listed" :value="adapter" disabled>{{ adapter }}</option>
            <option v-for="device in core.devices" :key="device.name" :value="device.name">
              {{ device.description || device.name }}{{ device.description ? ' · ' + device.name : '' }}
            </option>
          </select>
          <button type="button" class="reload" :disabled="locked || !!adapterBusy" @click="queryAdapter()">
            {{ adapterBusy === 'loading' ? t.loading : a.refresh }}
          </button>
          <button id="test-adapter" type="button" class="reload" :disabled="locked || !!adapterBusy || !adapter || !listed"
                  @click="queryAdapter(true)">{{ adapterBusy === 'testing' ? a.testing : a.test }}</button>
        </div>
        <div aria-live="polite">
          <p v-if="adapterWriteError" role="alert">{{ a.write }}</p>
          <p v-if="adapterResult">{{ a[adapterResult] }}</p>
          <p v-else-if="!adapterBusy && core.devicesError">{{ a.failed }}</p>
          <p v-else-if="!adapterBusy && adapter && !listed">{{ a.missing }}</p>
          <p v-else-if="!adapterBusy && !core.devices?.length">{{ a.empty }}</p>
        </div>
        <p class="hint">{{ a.hint }}</p>
      </section>
      <section>
        <h2>{{ d.desktop }}</h2>
        <button v-for="key in ['tray','overlay'] as const" :key="key" type="button"
                class="row" :class="key" role="switch" :aria-checked="prefs[key]" :aria-label="d[key]"
                :disabled="locked" @click="prefs[key] = !prefs[key]; changed('desktop')">
          <span>{{ d[key] }}
            <small v-if="settings.committed?.values.desktop[key]">
              {{ d.actual }} · {{ actual ? d[actual[key]] : d.unavailable }}
            </small>
          </span>
          <span class="state" aria-hidden="true">{{ prefs[key] ? t.on : t.off }}<i/></span>
        </button>
        <button type="button" class="row minimap" role="switch" :aria-checked="prefs.minimap" :aria-label="d.minimap"
                :disabled="locked || !prefs.overlay" @click="prefs.minimap = !prefs.minimap; changed('desktop')">
          <span>{{ d.minimap }}</span>
          <span class="state" aria-hidden="true">{{ prefs.minimap ? t.on : t.off }}<i/></span>
        </button>
        <div class="row">
          <label for="corner">{{ d.corner }}</label>
          <select id="corner" v-model="prefs.corner" :disabled="locked || !prefs.overlay" @change="changed('desktop')">
            <option v-for="corner in ['topLeft','topRight','bottomLeft','bottomRight'] as const"
                    :key="corner" :value="corner">{{ d[corner] }}</option>
          </select>
        </div>
      </section>
      <section>
        <h2>{{ d.local }}</h2>
        <p>{{ d.reminders }}</p>
        <div class="row channels">
          <label v-for="key in channels" :key="key">
            <input :id="key" v-model="prefs[key]" type="checkbox" :disabled="locked" @change="changed('desktop')">
            {{ d[key] }}
          </label>
        </div>
        <button class="row quiet" type="button" role="switch" :aria-checked="prefs.quiet"
                :disabled="locked" @click="prefs.quiet = !prefs.quiet; changed('desktop')">
          <span>{{ d.quiet }}</span>
          <span class="state" aria-hidden="true">{{ prefs.quiet ? t.on : t.off }}<i/></span>
        </button>
        <div class="row times">
          <label v-for="key in ['start','end'] as const" :key="key">
            {{ d[key] }}
            <input :id="key === 'start' ? 'quietStart' : 'quietEnd'" :value="time(prefs[key])"
                   type="time" :disabled="locked || (!prefs.quiet && prefs[key] >= 0)" @input="editTime(key,$event)">
          </label>
        </div>
        <p v-if="badTime" role="alert">{{ d.different }}</p>
        <div class="row" aria-live="polite">
          <button v-if="!remote" type="button" class="reload test-notice"
                  :disabled="locked || dirty || !!invalid.length || !channels.some(key => prefs[key])"
                  @click="sendTest">{{ d.test }}</button>
          <span v-if="testError">{{ d.failed }}</span>
          <div v-if="delivery">
            <strong v-if="delivery.inApp === 'submitted'">{{ d.notice }}</strong>
            <p v-for="key in channels" :key="key">{{ d[key] }} · {{ d[delivery[key]] }}</p>
            <small v-if="delivery.windows === 'submitted'">{{ d.accepted }}</small>
          </div>
        </div>
      </section>
      <div v-if="invalid.length && !settings.blocked" class="repairs">
        <label v-for="key in invalid" :key="key">
          <input v-model="confirmed" type="checkbox" :value="key" :disabled="locked">
          {{ t.confirmValue }} · {{ key === 'desktop' ? d.desktop : t[key] }}{{ t.separator }}
          {{ key === 'desktop' ? d.review : key === 'locale' ? language : draft[key] ? t.on : t.off }}
        </label>
      </div>
      <div class="actions">
        <span role="status" :class="{ applied }">{{ status }}</span>
        <button type="submit" :disabled="!canApply">{{ t.apply }}</button>
      </div>
    </form>
    <dialog ref="dialog" aria-labelledby="leave" @cancel.prevent="decide(false)">
      <h2 id="leave">{{ t.leave }}</h2>
      <div class="actions">
        <button class="stay" autofocus @click="decide(false)">{{ t.stay }}</button>
        <button class="discard" @click="decide(true)">{{ t.discard }}</button>
      </div>
    </dialog>
    </template>
  </CombatShell>
</template>

<style scoped>
h1 { border-left: 1px solid var(--colors-stone-700); margin-left: 6px; padding-left: 14px; font-weight: 600; font-size: 1.12em }
form {
  font-size: max(14px, 1em);
  --inset: clamp(14px, 3vw, 24px);
  width: min(100%, 690px); margin-inline: auto; flex: none; overflow-wrap: anywhere;
  display: grid; gap: clamp(12px, 3vh, 26px); padding: clamp(12px, 5vh, 54px) 8px;
}
section, dialog {
  background: var(--colors-stone-900); border: 1px solid var(--colors-stone-800);
  border-radius: 10px; padding: 0 var(--inset);
}
h2 { padding-top: 1.1em; color: var(--colors-yellow-400); font-weight: 600 }
.row, .actions, .notice {
  display: flex; gap: 10px; align-items: center; justify-content: space-between; flex-wrap: wrap;
}
.row { padding-block: 1em; width: 100%; font-weight: 500; text-align: left }
.row span:first-child { flex: 1 }
button.row { min-height: 48px; border-radius: 5px }
.field { border-top: 1px solid var(--colors-stone-800); padding-left: 1.6em; position: relative }
.field::before {
  content: ''; position: absolute; left: .25em; top: calc(50% - .7em);
  width: .75em; height: .75em; border: solid var(--colors-stone-400); border-width: 0 0 1px 1px;
}
.state { display: flex; align-items: center; gap: .8em; color: var(--colors-stone-400); font-size: .93em }
.state i { width: 40px; border-radius: 15px; padding: 3px; background: var(--colors-stone-700) }
.state i::after { display: block; content: ''; width: 16px; height: 16px; border-radius: 50%; background: white }
[aria-checked=true] .state { color: var(--colors-yellow-400) }
[aria-checked=true] i { background: currentColor }
[aria-checked=true] i::after { margin-left: auto; background: var(--colors-stone-950) }
.hint { padding-top: 6px; color: var(--colors-stone-400); font-size: .92em; padding-bottom: 1.35em; line-height: 1.6 }
select, .actions button, .reload {
  min-height: 38px; padding: .5em 1em; border: 1px solid var(--colors-stone-700);
  border-radius: 6px; background: var(--colors-stone-800); color: inherit;
}
select { width: min(100%, 11em) }
.adapter select { width: 100%; min-width: 0; flex: 1 1 16em; text-overflow: ellipsis }
.adapter .row { justify-content: flex-start }
@media (max-width: 520px) { .adapter select { flex: none } }
.actions button { font-weight: 600; min-width: 7em }
.actions button[type=submit] { margin-left: auto }
.actions button[type=submit]:enabled, .actions button.stay {
  background: var(--colors-yellow-400); border-color: transparent; color: var(--colors-stone-950);
}
form .row:enabled:hover { background: var(--colors-stone-800) }
:focus-visible { outline: 2px solid var(--colors-yellow-400); outline-offset: 3px }
[role=status] { color: var(--colors-stone-100) }
.applied::before { content: '✓'; margin-right: .5em; color: var(--colors-yellow-400) }
.notice, .repairs { padding: 14px; border-radius: 8px; color: var(--colors-amber-300); background: var(--colors-amber-950) }
.notice p { flex: 1 1 14em }
.repairs label { display: flex; align-items: center; gap: .6em; padding-block: 6px }
small { display: block; color: var(--colors-stone-400); margin-top: 4px }
.channels label, .times label { display: flex; align-items: center; gap: .6em }
input[type=time] { color-scheme: dark; padding: 6px; border-radius: 4px; background: var(--colors-stone-800) }
@media (max-width: 520px) {
  .row:not(button), button.row { flex-direction: column; align-items: flex-start }
  select { width: 100% }
}
input[type=checkbox] { width: 18px; height: 18px; accent-color: var(--colors-yellow-400) }
dialog { margin: auto; width: min(calc(100% - 32px), 400px); padding: 24px; color: inherit; border-color: var(--colors-stone-700) }
dialog::backdrop { background: rgb(0 0 0 / .68) }
dialog h2 { padding: 0 0 22px; color: inherit; font-size: 1.2em }
dialog .actions { justify-content: flex-end }
@media (max-height: 480px) {
  form { padding-block: 4px; gap: 8px }
  h2 { padding-top: 8px }
  .row { padding-block: 6px }
  .hint { padding-bottom: 8px }
}
</style>
