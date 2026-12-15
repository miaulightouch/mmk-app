<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { useCoreStore, type PaceName, type RegionName } from '../stores/core'
import { CaptureState, DiagnosticKind, VersionFailure, VersionState } from '../proto/gen/mmk_pb'

const core = useCoreStore()
const now = ref(Date.now())
const path = ref('')
const pace = ref<PaceName>('FAST')
let tick: ReturnType<typeof setInterval> | undefined

onMounted(() => {
  tick = setInterval(() => (now.value = Date.now()), 250)
})
onUnmounted(() => {
  clearInterval(tick)
})

function restartIn(nextInMs: number) {
  const left = Math.max(0, nextInMs - (now.value - core.stateAt))
  return (left / 1000).toFixed(1)
}

function pongAge(ms: number | null) {
  return ms === null ? '-' : `${((now.value - ms) / 1000).toFixed(1)} s`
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
          <p>上次結束碼：{{ core.state.last_exit ?? '-' }}</p>
          <p v-if="core.state.interrupted">上次執行被中斷（不會自動重送）</p>
          <pre class="max-h-48 overflow-auto bg-gray-100 p-2">{{ core.state.last_stderr.join('\n') }}</pre>
        </template>
        <p v-else-if="core.state.kind === 'Incompatible'">
          核心的合約版本（{{ core.state.core_major }}）與本程式不相容；請更新核心或程式，不會自動重啟。
        </p>
        <p v-else-if="core.state.kind === 'NotFound'">找不到核心執行檔。</p>
        <template v-else-if="core.state.kind === 'Running'">
          <p>核心版本：{{ core.state.core_version }}{{ core.state.dev_build ? '（dev）' : '' }}</p>
          <p>
            最後 Pong：{{ pongAge(core.state.last_pong_ms) }} 前，來回
            {{ core.state.rtt_ms === null ? '-' : core.state.rtt_ms.toFixed(1) + ' ms' }}
          </p>
        </template>
      </template>
    </section>

    <section>
      <h2 class="font-bold">Hello</h2>
      <p v-if="!core.hello">（尚未收到）</p>
      <p v-else>
        contract {{ core.hello.contractMajor }}，版本 {{ core.hello.coreVersion }}，dev
        {{ core.hello.devBuild }}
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
    </section>
  </main>
</template>
