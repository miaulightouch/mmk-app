<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { useCoreStore, type PaceName, type RegionName } from '../stores/core'
import type { FailReason } from '../core/client'
import {
  levelSerial,
  realDeps,
  runLevel,
  stressBusy,
  stressMode,
  type Level,
  type LevelResult,
} from '../core/stress'
import { CaptureState, DiagnosticKind, VersionFailure, VersionState } from '../proto/gen/mmk_pb'

const core = useCoreStore()
// Page clock (performance.now()), so a change of the system clock moves nothing here.
const now = ref(performance.now())
const path = ref('')
const pace = ref<PaceName>('FAST')
let tick: ReturnType<typeof setInterval> | undefined

// Stress test panel, shown only when the app was started for a stress run. The
// list of recent facts is the screen load the test measures.
const SHOWN_FACTS = 200
const level = ref<Level>({ factsPerSec: 1000, factBytes: 128, seconds: 5 })
// Each entry carries the level it came from, so keys stay unique across levels.
const recent = shallowRef<{ run: number; seq: bigint }[]>([])
const factCount = ref(0)
// An empty or non-numeric input reads as '' or NaN and cannot start a level.
const levelValid = computed(() => {
  const l = level.value
  const whole = (n: unknown, min: number) => Number.isInteger(n) && (n as number) >= min
  return whole(l.factsPerSec, 1) && whole(l.factBytes, 0) && whole(l.seconds, 1)
})
const canStart = computed(() => levelValid.value && !stressBusy.value)
const stressResult = shallowRef<LevelResult | null>(null)
const stressError = ref('')
let offFacts: (() => void) | undefined

async function runStress() {
  if (!canStart.value) return
  stressError.value = ''
  stressResult.value = null
  try {
    stressResult.value = await runLevel({ ...level.value }, realDeps(core))
  } catch (e) {
    stressError.value = String(e)
  }
}

onMounted(() => {
  tick = setInterval(() => (now.value = performance.now()), 250)
})
// The panel's fact list listens only while the stress panel is shown.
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

const REASONS: Record<FailReason, string> = {
  exited: '核心結束',
  pong_timeout: 'Pong 逾時',
  hello_timeout: 'Hello 逾時',
  resend_timeout: '重送設定逾時',
  frame_too_long: '訊框長度超過上限',
  truncated: '訊框被截斷',
  bad_frame: '訊框無法解碼',
  io: '管線讀寫失敗',
  spawn_failed: '無法啟動核心',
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
      <h1 class="text-xl font-bold">核心診斷（開發用）</h1>
      <RouterLink to="/">首頁</RouterLink>
    </header>

    <section>
      <h2 class="font-bold">Supervisor</h2>
      <p v-if="!core.state">讀取中...</p>
      <template v-else>
        <p>狀態：{{ core.state.kind }}</p>
        <template v-if="core.state.kind === 'Starting'">
          <p>第 {{ core.state.attempt }} 次啟動</p>
        </template>
        <template v-else-if="core.state.kind === 'Restarting'">
          <p>第 {{ core.state.attempt }} 次啟動，{{ restartIn(core.state.next_in_ms) }} s 後重試</p>
          <p>原因：{{ REASONS[core.state.reason] }}，上次結束碼：{{ core.state.last_exit ?? '-' }}</p>
          <pre class="max-h-48 overflow-auto bg-gray-100 p-2">{{ core.state.last_stderr.join('\n') }}</pre>
        </template>
        <p v-else-if="core.state.kind === 'Incompatible'">
          核心的合約版本（{{ core.state.core_major }}）與本程式不相容；請更新核心或程式，不會自動重啟。
        </p>
        <p v-else-if="core.state.kind === 'NotFound'">找不到核心執行檔。</p>
        <template v-else-if="core.state.kind === 'Running'">
          <p>核心版本：{{ core.state.core_version }}{{ core.state.dev_build ? '（dev）' : '' }}</p>
          <p>
            最後 Pong：{{ pongAge(core.state.pong_age_ms) }} 前，來回
            {{ core.state.rtt_ms === null ? '-' : core.state.rtt_ms.toFixed(1) + ' ms' }}
          </p>
        </template>
        <p v-if="core.interrupted">上次執行被中斷（不會自動重送），下次設定後清除</p>
      </template>
    </section>

    <section>
      <h2 class="font-bold">Hello</h2>
      <p v-if="core.state?.kind !== 'Running'">（尚未收到）</p>
      <p v-else>
        contract {{ core.state.contract_major }}，版本 {{ core.state.core_version }}，dev
        {{ core.state.dev_build }}
      </p>
    </section>

    <section>
      <h2 class="font-bold">Status</h2>
      <p v-if="!core.status">（尚無）</p>
      <dl v-else class="grid grid-cols-[repeat(auto-fill,minmax(14rem,1fr))] gap-x-4">
        <template v-for="(value, key) in core.status" :key="key">
          <div v-if="key !== 'decode_latency' && key !== 'output_latency'" class="flex justify-between">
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
      <h2 class="font-bold">版本狀態</h2>
      <p v-if="!core.version">（尚未收到）</p>
      <template v-else>
        <p>
          {{ VersionState[core.version.state] }}
          <template v-if="core.version.failure !== VersionFailure.NONE">
            / {{ VersionFailure[core.version.failure] }}
          </template>
        </p>
        <p>停用的 model：{{ core.version.disabledModels.join(', ') || '無' }}</p>
      </template>
    </section>

    <section>
      <h2 class="font-bold">診斷（最新 {{ core.diagnostics.length }} 筆，新的在前）</h2>
      <ul class="max-h-48 overflow-auto">
        <li v-for="(d, i) in core.diagnostics" :key="i">
          {{ DiagnosticKind[d.kind] }} model {{ d.model }} conn {{ d.conn }}
        </li>
      </ul>
    </section>

    <section>
      <h2 class="font-bold">流量</h2>
      <p>每秒事件數：{{ core.eventsPerSec }}，每秒位元組：{{ core.bytesPerSec }}</p>
      <p>收到的事實：{{ core.factsReceived }}，app_dropped：{{ core.appDropped }}</p>
      <p>核心內部重置次數：{{ core.coreResets }}</p>
      <p v-if="core.captureEnded">擷取已結束</p>
    </section>

    <section class="space-y-2">
      <h2 class="font-bold">控制</h2>
      <p v-if="core.lastError" class="text-red-600">{{ core.lastError }}</p>
      <div class="flex items-center gap-2">
        <label>
          地區
          <select v-model="core.region">
            <option v-for="r in (['TW', 'JP'] as RegionName[])" :key="r" :value="r">{{ r }}</option>
          </select>
        </label>
        <button type="button" @click="core.startLive()">自動即時擷取</button>
        <button type="button" @click="core.stop()">停止</button>
      </div>
      <div class="flex items-center gap-2">
        <input v-model="path" class="w-96 border px-1" placeholder="錄檔路徑" />
        <select v-model="pace">
          <option value="FAST">FAST</option>
          <option value="REALTIME">REALTIME</option>
        </select>
        <button type="button" :disabled="!path" @click="core.startRecording(path, pace)">
          播放錄檔
        </button>
      </div>
      <div class="space-y-1">
        <button type="button" @click="core.listDevices()">列出裝置</button>
        <p v-if="core.devicesError" class="text-red-600">{{ core.devicesError }}</p>
        <ul v-else-if="core.devices">
          <li v-for="(d, i) in core.devices" :key="i">
            {{ d.name }}：{{ d.description }}{{ d.loopback ? '（loopback）' : '' }}
          </li>
          <li v-if="core.devices.length === 0">（沒有裝置）</li>
        </ul>
      </div>
    </section>

    <section v-if="stressMode" class="space-y-2">
      <h2 class="font-bold">壓力測試</h2>
      <div class="flex items-center gap-2">
        <label>每秒事實 <input v-model.number="level.factsPerSec" type="number" class="w-24 border px-1" /></label>
        <label>每筆位元組 <input v-model.number="level.factBytes" type="number" class="w-20 border px-1" /></label>
        <label>秒數 <input v-model.number="level.seconds" type="number" class="w-16 border px-1" /></label>
        <button type="button" :disabled="!canStart" @click="runStress()">
          {{ stressBusy ? '執行中...' : '開始' }}
        </button>
      </div>
      <p v-if="stressError" class="text-red-600">{{ stressError }}</p>
      <pre v-if="stressResult" class="max-h-48 overflow-auto bg-gray-100 p-2">{{
        JSON.stringify(stressResult, null, 2)
      }}</pre>
      <p>畫面上的事實：{{ factCount }}（最近 {{ SHOWN_FACTS }} 筆）</p>
      <ul class="max-h-48 overflow-auto">
        <li v-for="f in recent" :key="`${f.run}-${f.seq}`">#{{ f.seq }}</li>
      </ul>
    </section>
  </main>
</template>
