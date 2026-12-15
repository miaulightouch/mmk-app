import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { defineStore } from 'pinia'
import { computed, ref, shallowRef, watch } from 'vue'
import * as client from '../core/client'
import type { EventMeta, SupervisorState } from '../core/client'
import { FrameQueue, onEachFrame } from '../core/frames'
import {
  ConfigureSchema,
  type Diagnostic,
  ErrorCode,
  type Event,
  type Hello,
  Pace,
  Region,
  StopSchema,
  type VersionStatus,
} from '../proto/gen/mmk_pb'

export interface Applied {
  event: Event
  meta: EventMeta
}

export type RegionName = 'TW' | 'JP'
export type PaceName = 'FAST' | 'REALTIME'

const MAX_DIAGNOSTICS = 100
const REGION_KEY = 'mmk.region'

function storedRegion(): RegionName {
  return localStorage.getItem(REGION_KEY) === 'JP' ? 'JP' : 'TW'
}

export const useCoreStore = defineStore('core', () => {
  const state = shallowRef<SupervisorState | null>(null)
  const hello = shallowRef<Hello | null>(null)
  const version = shallowRef<VersionStatus | null>(null)
  const diagnostics = shallowRef<Diagnostic[]>([])
  const factsReceived = ref(0)
  const captureEnded = ref(false)
  const coreResets = ref(0)
  const eventsPerSec = ref(0)
  const bytesPerSec = ref(0)
  const lastError = ref('')
  const region = ref<RegionName>(storedRegion())
  watch(region, (r) => localStorage.setItem(REGION_KEY, r), { flush: 'sync' })

  const status = computed(() => (state.value?.kind === 'Running' ? state.value.status : null))
  const appDropped = computed(() => (state.value?.kind === 'Running' ? state.value.app_dropped : 0))

  let windowEvents = 0
  let windowBytes = 0

  function resetSession() {
    hello.value = null
    version.value = null
    diagnostics.value = []
    factsReceived.value = 0
    captureEnded.value = false
    coreResets.value = 0
  }

  function setState(next: SupervisorState) {
    // A restarted core's earlier events may be lost, so its views start over.
    if (next.kind === 'Restarting' && state.value?.kind !== 'Restarting') resetSession()
    state.value = next
  }

  function applyEvents(items: Applied[]) {
    const fresh: Diagnostic[] = []
    for (const { event, meta } of items) {
      windowEvents += 1
      windowBytes += meta.bytes
      const body = event.body
      switch (body.case) {
        case 'hello':
          hello.value = body.value
          break
        case 'version':
          version.value = body.value
          break
        case 'diagnostic':
          fresh.push(body.value)
          break
        case 'coreReset':
          coreResets.value += 1
          break
        case 'captureEnded':
          captureEnded.value = true
          break
        case 'facts':
          factsReceived.value += body.value.facts.length
          break
      }
    }
    if (fresh.length > 0) {
      diagnostics.value = [...fresh.reverse(), ...diagnostics.value].slice(0, MAX_DIAGNOSTICS)
    }
  }

  /** Applies one frame's batch, then gives its bytes back to the core side. */
  function applyAndAck(items: Applied[]) {
    applyEvents(items)
    const bytes = items.reduce((sum, i) => sum + i.meta.bytes, 0)
    client.ack(bytes)?.catch(() => {})
  }

  async function send(body: Parameters<typeof client.request>[0]) {
    try {
      const out = await client.request(body)
      lastError.value = out?.case === 'error' ? `core refused: ${ErrorCode[out.value.code]}` : ''
    } catch (e) {
      lastError.value = String(e)
    }
  }

  async function configure(source: MessageInitShape<typeof ConfigureSchema>['source']) {
    captureEnded.value = false
    const value = create(ConfigureSchema, {
      source,
      client: { region: Region[region.value], root: '' },
      support: [],
      dataDir: await client.dataDir(),
    })
    await send({ case: 'configure', value })
  }

  function startLive() {
    return configure({ case: 'live', value: { device: '' } })
  }

  function startRecording(path: string, pace: PaceName) {
    return configure({ case: 'recording', value: { path, pace: Pace[pace] } })
  }

  function stop() {
    return send({ case: 'stop', value: create(StopSchema) })
  }

  let stopFrames: (() => void) | null = null
  let unlisten: (() => void) | null = null
  let timer: ReturnType<typeof setInterval> | null = null

  async function init() {
    if (stopFrames) return
    const queue = new FrameQueue<Applied>()
    stopFrames = onEachFrame(queue, applyAndAck)
    timer = setInterval(() => {
      eventsPerSec.value = windowEvents
      bytesPerSec.value = windowBytes
      windowEvents = 0
      windowBytes = 0
    }, 1000)
    // Subscribe first: events sent before it are lost, but the state can be
    // read afterwards. A state event that lands meanwhile is newer than the read.
    await client.subscribe((event, meta) => queue.push({ event, meta }))
    let sawEvent = false
    unlisten = await client.onState((s) => {
      sawEvent = true
      setState(s)
    })
    const current = await client.state()
    if (!sawEvent) setState(current)
  }

  function dispose() {
    stopFrames?.()
    stopFrames = null
    unlisten?.()
    unlisten = null
    if (timer) clearInterval(timer)
    timer = null
  }

  return {
    state,
    hello,
    status,
    version,
    diagnostics,
    factsReceived,
    captureEnded,
    coreResets,
    eventsPerSec,
    bytesPerSec,
    appDropped,
    region,
    lastError,
    setState,
    applyEvents,
    applyAndAck,
    startLive,
    startRecording,
    stop,
    init,
    dispose,
  }
})
