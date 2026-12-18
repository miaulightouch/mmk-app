<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { useCoreStore, type RegionName } from '../stores/core'
import { strings } from '../combat/i18n'
import { useSettingsStore } from '../stores/settings'
import { levelSerial, stressMode } from '../core/stress'
import { CaptureState, DiagnosticKind, VersionFailure, VersionState } from '../proto/gen/mmk_pb'

const core = useCoreStore()
// Page clock (performance.now()), so a change of the system clock moves nothing here.
const now = ref(performance.now())
let tick: ReturnType<typeof setInterval> | undefined

// The list of recent facts, shown only when the app was started for a stress
// run: it is the screen load the test measures. The run itself is automatic.
const SHOWN_FACTS = 200
// Each entry carries the level it came from, so keys stay unique across levels.
const recent = shallowRef<{ run: number; seq: bigint }[]>([])
const factCount = ref(0)
let offFacts: (() => void) | undefined

onMounted(() => {
  tick = setInterval(() => (now.value = performance.now()), 250)
})
// The fact list listens only while it is shown.
watch(
  stressMode,
  (on) => {
    offFacts?.()
    offFacts = undefined
    if (!on) return
    offFacts = core.onFacts((o) => {
      factCount.value += o.seqs.length
      const run = levelSerial.value
      const fresh = o.seqs.slice(-SHOWN_FACTS).map((seq) => ({ run, seq }))
      recent.value = [...fresh, ...recent.value].slice(0, SHOWN_FACTS)
    })
  },
  { immediate: true },
)
onUnmounted(() => {
  clearInterval(tick)
  offFacts?.()
})

const settings = useSettingsStore()
const t = computed(() => strings[settings.locale])
const versionSource = computed(() => core.version?.sourceGeneration ?? core.combatFacts.sourceGeneration)
function diagnosticError(error: string | null) {
  if (error?.startsWith('core refused: ')) {
    return t.value.refused + t.value.separator + error.slice('core refused: '.length)
  }
  switch (error) {
    case 'notStarted': return t.value.notStarted
    case 'Error: unknownMode': return t.value.unknownMode
    case 'unexpected answer': return t.value.unexpected
    default: return error
  }
}

function restartIn(nextInMs: number) {
  const left = Math.max(0, nextInMs - (now.value - core.stateAt))
  return (left / 1000).toFixed(1)
}

// The app works the age out when it reads or publishes the state; the page adds
// only its own elapsed time since then (performance.now()).
function pongAge(ageMs: number | null) {
  if (ageMs === null) return '-'
  // The tick can lag the state's arrival, so never show a negative age.
  const since = Math.max(0, now.value - core.stateAt)
  return `${((ageMs + since) / 1000).toFixed(1)} s`
}
</script>

<template>
  <main class="p-4 font-mono text-sm space-y-4">
    <header class="flex items-center gap-4">
      <h1 class="text-xl font-bold">{{ t.diagnostics }}</h1>
      <RouterLink to="/">{{ t.home }}</RouterLink>
    </header>

    <section>
      <h2 class="font-bold">{{ t.supervisor }}</h2>
      <p v-if="!core.state">{{ t.loading }}…</p>
      <template v-else>
        <p>{{ t.state }}{{ t.separator }}{{ t.states[core.state.kind] }}</p>
        <template v-if="core.state.kind === 'Starting'">
          <p>{{ t.attempt }}{{ t.separator }}{{ core.state.attempt }}</p>
        </template>
        <template v-else-if="core.state.kind === 'Restarting'">
          <p>{{ t.attempt }}{{ t.separator }}{{ core.state.attempt }} · {{ t.retryAfter }} {{ restartIn(core.state.next_in_ms) }} s</p>
          <p>{{ t.reason }}{{ t.separator }}{{ t.reasons[core.state.reason] }} · {{ t.exitCode }}{{ t.separator }}{{ core.state.last_exit ?? '-' }}</p>
          <pre class="max-h-48 overflow-auto bg-gray-100 p-2">{{ core.state.last_stderr.join('\n') }}</pre>
        </template>
        <p v-else-if="core.state.kind === 'Incompatible'">
          {{ t.incompatible }} ({{ t.contract }} {{ core.state.core_major }})
        </p>
        <p v-else-if="core.state.kind === 'NotFound'">{{ t.notFound }}</p>
        <template v-else-if="core.state.kind === 'Running'">
          <p>
            {{ t.coreVersion }}{{ t.separator }}{{ core.state.core_version }}{{ core.state.dev_build ? ' (dev)' : '' }} · {{ t.contract }}
            {{ core.state.contract_major }}
          </p>
          <p>
            {{ t.pong }}{{ t.separator }}{{ pongAge(core.state.pong_age_ms) }} · {{ t.roundTrip }}
            {{ core.state.rtt_ms === null ? '-' : core.state.rtt_ms.toFixed(1) + ' ms' }}
          </p>
        </template>
        <p v-if="core.interrupted">{{ t.interrupted }}</p>
        <p v-if="core.resendError" class="text-red-600">
          {{ t.resendFailed }} ({{ core.resendError }})
        </p>
      </template>
    </section>

    <section>
      <h2 class="font-bold">{{ t.sourceStatus }}</h2>
      <p v-if="!core.status">{{ t.none }}</p>
      <dl v-else class="grid grid-cols-[repeat(auto-fill,minmax(14rem,1fr))] gap-x-4">
        <template v-for="(value, key) in core.status" :key="key">
          <div v-if="key !== 'decode_latency' && key !== 'output_latency' && !(key === 'error' && core.status.state === CaptureState.ERROR)" class="flex justify-between">
            <dt>{{ key }}</dt>
            <dd>{{ key === 'state' ? CaptureState[value as number] : value }}</dd>
          </div>
        </template>
        <div v-for="k in ['decode_latency', 'output_latency'] as const" :key="k" class="flex justify-between">
          <dt>{{ k }}</dt>
          <dd>
            <template v-if="core.status[k]">
              p50 {{ core.status[k]!.p50_us }} / p99 {{ core.status[k]!.p99_us }} / max
              {{ core.status[k]!.max_us }} us / n {{ core.status[k]!.samples }}
            </template>
            <template v-else>-</template>
          </dd>
        </div>
      </dl>
    </section>

    <section>
      <h2 class="font-bold">
        {{ t.versionStatus }}
        <template v-if="versionSource"> · {{ t.source }} {{ versionSource }}</template>
        <template v-else-if="core.version"> · {{ t.process }}</template>
      </h2>
      <p v-if="!core.version">{{ t.notReceived }}</p>
      <template v-else>
        <p>
          {{ VersionState[core.version.state] }}
          <template v-if="core.version.failure !== VersionFailure.NONE">
            / {{ VersionFailure[core.version.failure] }}
          </template>
        </p>
        <p>{{ t.disabledModels }}{{ t.separator }}{{ core.version.disabledModels.join(', ') || t.none }}</p>
      </template>
    </section>

    <section>
      <h2 class="font-bold">{{ t.latestDiagnostics }} · {{ core.diagnostics.length }}</h2>
      <ul class="max-h-48 overflow-auto">
        <li v-for="(d, i) in core.diagnostics" :key="i">
          {{ d.sourceGeneration ? t.source + ' ' + d.sourceGeneration : t.process }} · {{ DiagnosticKind[d.kind] }} model {{ d.model }} conn {{ d.conn }}
        </li>
      </ul>
    </section>

    <section>
      <h2 class="font-bold">{{ t.traffic }}</h2>
      <p>{{ t.eventRate }}{{ t.separator }}{{ core.eventsPerSec }} · {{ t.byteRate }}{{ t.separator }}{{ core.bytesPerSec }}</p>
      <p>{{ t.factsReceived }}{{ t.separator }}{{ core.factsReceived }} · app_dropped{{ t.separator }}{{ core.appDropped }}</p>
      <p>{{ t.resets }}{{ t.separator }}{{ core.coreResets }}</p>
      <p v-if="core.captureEnded">{{ t.captureEnded }}</p>
    </section>

    <section class="space-y-2">
      <h2 class="font-bold">{{ t.captureDiagnostics }}</h2>
      <p v-if="core.captureError" class="text-red-600">{{ diagnosticError(core.captureError) }}</p>
      <div class="flex items-center gap-2">
        <label v-if="core.liveMode">
          {{ t.region }}
          <select v-model="core.region">
            <option v-for="r in (['TW', 'JP'] as RegionName[])" :key="r" :value="r">{{ r }}</option>
          </select>
        </label>
        <button v-if="core.canRetry" type="button" @click="core.retry()">{{ t.retry }}</button>
      </div>
      <div v-if="core.liveMode" class="space-y-1">
        <button type="button" @click="core.listDevices()">{{ t.listDevices }}</button>
        <p v-if="core.devicesError" class="text-red-600">{{ diagnosticError(core.devicesError) }}</p>
        <ul v-else-if="core.devices">
          <li v-for="(d, i) in core.devices" :key="i">
            <button type="button" :disabled="!core.liveMode" @click="core.startLive(false, d.name)">{{ t.useDevice }}</button>
            {{ d.name }}{{ t.separator }}{{ d.description }}{{ d.loopback ? ' (loopback)' : '' }}
          </li>
          <li v-if="core.devices.length === 0">{{ t.noDevices }}</li>
        </ul>
      </div>
    </section>

    <section v-if="stressMode" class="space-y-2">
      <h2 class="font-bold">{{ t.stress }}</h2>
      <p>{{ t.displayed }}{{ t.separator }}{{ factCount }} ({{ t.latest }} {{ SHOWN_FACTS }})</p>
      <ul class="max-h-48 overflow-auto">
        <li v-for="f in recent" :key="`${f.run}-${f.seq}`">#{{ f.seq }}</li>
      </ul>
    </section>
  </main>
</template>
