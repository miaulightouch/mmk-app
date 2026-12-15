import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { defineStore } from 'pinia'
import { computed, ref, shallowRef, watch } from 'vue'
import * as client from '../core/client'
import { clock } from '../core/clock'
import type { EventMeta, SupervisorState } from '../core/client'
import { FrameQueue, onEachFrame } from '../core/frames'
import type { FactObservation, Level } from '../core/stress'
import {
  ConfigureSchema,
  type Diagnostic,
  ErrorCode,
  type Event,
  type Fact,
  type Hello,
  Pace,
  Region,
  StopSchema,
  type VersionStatus,
} from '../proto/gen/mmk_pb'

export interface Applied {
  event: Event
  meta: EventMeta
  /** When the message reached the page: page clock (ms) and the app's clock (ns). */
  arrived?: { perfMs: number; monoNs: bigint }
}

export type RegionName = 'TW' | 'JP'
export type PaceName = 'FAST' | 'REALTIME'

const MAX_DIAGNOSTICS = 100

// Durations are measured on performance.now() and on the app's monotonic clock
// (lined up with it by `clock`). Neither moves when the system clock is set, so
// a clock step cannot leave a stuck offset in anything shown. Date.now() is for
// a time of day only.
const perfMs = () => performance.now()

/** How often the page clock is lined up with the app's again (ms). */
const RECALIBRATE_MS = 10_000

const REGION_KEY = 'mmk.region'

function storedRegion(): RegionName {
  return localStorage.getItem(REGION_KEY) === 'JP' ? 'JP' : 'TW'
}

export const useCoreStore = defineStore('core', () => {
  const state = shallowRef<SupervisorState | null>(null)
  // When the current state arrived (ms since the epoch), for the restart countdown.
  const stateAt = ref(0)
  // Steps of the system clock seen by the current session; a change means the
  // calibration may be off.
  let clockSteps = -1
  const undecodable = ref(0)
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

  const factTaps = new Set<(o: FactObservation) => void>()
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

  function recalibrate() {
    clock.calibrate().catch((e) => console.error('clock calibration failed', e))
  }

  function setState(next: SupervisorState) {
    // A restarted core's earlier events may be lost, so its views start over.
    if (next.kind === 'Restarting' && state.value?.kind !== 'Restarting') resetSession()
    state.value = next
    stateAt.value = perfMs()
    if (next.kind === 'Running' && next.clock_steps !== clockSteps) {
      clockSteps = next.clock_steps
      recalibrate()
    }
  }

  /** Calls cb for every applied fact batch; returns the unsubscribe. */
  function onFacts(cb: (o: FactObservation) => void): () => void {
    factTaps.add(cb)
    return () => void factTaps.delete(cb)
  }

  function observe(
    facts: Fact[],
    meta: EventMeta,
    sentUnixNs: bigint,
    arrived: { perfMs: number; monoNs: bigint },
    appliedPerfMs: number,
  ) {
    const seqs: bigint[] = []
    for (const f of facts) if (f.body.case === 'synthetic') seqs.push(f.body.value.seq)
    const o: FactObservation = {
      seqs,
      sentUnixNs,
      receivedUnixNs: meta.receivedUnixNs,
      forwardedMonoNs: meta.forwardedMonoNs,
      clockSuspect: meta.clockSuspect,
      bytes: meta.bytes,
      arrivedMonoNs: arrived.monoNs,
      arrivedPerfMs: arrived.perfMs,
      appliedPerfMs,
    }
    for (const cb of factTaps) cb(o)
  }

  function applyEvents(items: Applied[]) {
    const fresh: Diagnostic[] = []
    const appliedPerfMs = factTaps.size > 0 ? perfMs() : 0
    for (const { event, meta, arrived } of items) {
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
          if (factTaps.size > 0) {
            observe(
              body.value.facts,
              meta,
              body.value.sentUnixNs,
              arrived ?? { perfMs: appliedPerfMs, monoNs: clock.appMonoNowNs() },
              appliedPerfMs,
            )
          }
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
    client.ack(bytes).catch((e) => console.error('core_ack failed', e))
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

  /** Starts the synthetic source; only for the stress test. */
  function startSynthetic(level: Level) {
    return configure({ case: 'synthetic', value: level })
  }

  function stop() {
    return send({ case: 'stop', value: create(StopSchema) })
  }

  let active = false
  let session = 0
  let teardown: (() => void) | null = null

  // Starts the app-wide subscription, drain and acknowledgements once. Pages
  // only read the store; `dispose` is for a full teardown.
  async function init() {
    if (active) return
    active = true
    const mine = ++session
    const stale = () => session !== mine
    const queue = new FrameQueue<Applied>()
    const flush = () => {
      const items = queue.drain()
      if (items.length > 0) applyAndAck(items)
    }
    // A hidden window gets no animation frames, so events are applied from the
    // message path instead, once per microtask.
    let flushScheduled = false
    const enqueue = (item: Applied) => {
      item.arrived = { perfMs: perfMs(), monoNs: clock.appMonoNowNs() }
      queue.push(item)
      if (document.hidden && !flushScheduled) {
        flushScheduled = true
        queueMicrotask(() => {
          flushScheduled = false
          flush()
        })
      }
    }
    const onVisibility = () => flush()
    document.addEventListener('visibilitychange', onVisibility)
    const stopFrames = onEachFrame(queue, applyAndAck)
    recalibrate()
    const calibrating = setInterval(recalibrate, RECALIBRATE_MS)
    const timer = setInterval(() => {
      eventsPerSec.value = windowEvents
      bytesPerSec.value = windowBytes
      windowEvents = 0
      windowBytes = 0
    }, 1000)
    let unlisten: (() => void) | null = null
    teardown = () => {
      stopFrames()
      clearInterval(timer)
      clearInterval(calibrating)
      document.removeEventListener('visibilitychange', onVisibility)
      unlisten?.()
      unlisten = null
    }
    try {
      // Subscribe first: events sent before it are lost, but the state can be
      // read afterwards. A state event that lands meanwhile is newer than the read.
      await client.subscribe(
        (event, meta) => enqueue({ event, meta }),
        (bytes) => {
          undecodable.value += 1
          client.ack(bytes).catch(() => {})
        },
      )
      if (stale()) {
        // Disposed while subscribing: that unsubscribe may have run first.
        if (!active) await client.unsubscribe().catch(() => {})
        return
      }
      let sawEvent = false
      const off = await client.onState((s) => {
        sawEvent = true
        setState(s)
      })
      if (stale()) {
        off()
        return
      }
      unlisten = off
      const current = await client.state()
      if (!stale() && !sawEvent) setState(current)
    } catch (e) {
      console.error('core subscription failed', e)
      if (!stale()) dispose()
    }
  }

  // Full teardown: stops draining and tells the core side nobody listens.
  function dispose() {
    session += 1
    active = false
    teardown?.()
    teardown = null
    client.unsubscribe().catch((e) => console.error('core_unsubscribe failed', e))
  }
  return {
    state,
    stateAt,
    undecodable,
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
    recalibrate,
    startRecording,
    startSynthetic,
    onFacts,
    stop,
    init,
    dispose,
  }
})
