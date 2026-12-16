import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { defineStore } from 'pinia'
import { computed, ref, shallowReactive, shallowRef, watch } from 'vue'
import * as client from '../core/client'
import type { EventMeta, SupervisorState } from '../core/client'
import { CombatFacts } from '../core/combatFacts'
import { FrameQueue, onEachFrame } from '../core/frames'
import type { FactObservation, Level } from '../core/stress'
import {
  ConfigureSchema,
  type Diagnostic,
  ErrorCode,
  type Device,
  type Event,
  ListDevicesSchema,
  Pace,
  Region,
  StopSchema,
  type VersionStatus,
} from '../proto/gen/mmk_pb'

interface Applied {
  event: Event
  meta: EventMeta
  /** When the message reached the page (performance.now() ms). */
  arrivedPerfMs: number
}

export type RegionName = 'TW' | 'JP'
export type PaceName = 'FAST' | 'REALTIME'

const MAX_DIAGNOSTICS = 100

// Durations are measured on performance.now(), which a change of the system clock
// cannot move. Date.now() is for a time of day only.
const perfMs = () => performance.now()

const REGION_KEY = 'mmk.region'

function storedRegion(): RegionName {
  return localStorage.getItem(REGION_KEY) === 'JP' ? 'JP' : 'TW'
}

export const useCoreStore = defineStore('core', () => {
  const state = shallowRef<SupervisorState | null>(null)
  // When the current state arrived, on the page clock (performance.now() ms), for
  // the restart countdown.
  const stateAt = ref(0)
  const version = shallowRef<VersionStatus | null>(null)
  const diagnostics = shallowRef<Diagnostic[]>([])
  const factsReceived = ref(0)
  const combatFacts = shallowReactive(new CombatFacts())
  const captureEnded = ref(false)
  // Internal resets of the core process, as the core last counted them.
  const coreResets = ref(0)
  const eventsPerSec = ref(0)
  const bytesPerSec = ref(0)
  const lastError = ref('')
  const devices = shallowRef<Device[] | null>(null)
  const devicesError = ref('')
  const region = ref<RegionName>(storedRegion())
  watch(region, (r) => localStorage.setItem(REGION_KEY, r), { flush: 'sync' })

  const status = computed(() => (state.value?.kind === 'Running' ? state.value.status : null))
  const appDropped = computed(() => (state.value?.kind === 'Running' ? state.value.app_dropped : 0))
  // The restarted core refused the configure that was resent to it.
  const resendError = computed(() =>
    state.value?.kind === 'Running' ? state.value.resend_error : null,
  )
  // A cut-short run's notice, carried by both states it can appear in.
  const interrupted = computed(
    () =>
      (state.value?.kind === 'Running' || state.value?.kind === 'Restarting') &&
      state.value.interrupted,
  )

  const factTaps = new Set<(o: FactObservation) => void>()
  let legacySyntheticActive = false
  let windowEvents = 0
  let windowBytes = 0

  function resetSession() {
    version.value = null
    diagnostics.value = []
    factsReceived.value = 0
    captureEnded.value = false
    legacySyntheticActive = false
    coreResets.value = 0
  }

  function setState(next: SupervisorState) {
    if (next.kind === 'Running') {
      const generation = BigInt(next.process_generation)
      if (combatFacts.acceptProcess(generation)) resetSession()
      if (!combatFacts.acceptsProcess(generation)) return
    } else if (next.kind === 'Restarting' || next.kind === 'Stopped' || next.kind === 'Incompatible') {
      const generation = BigInt(next.process_generation)
      if (generation < combatFacts.processGeneration) return
      if (combatFacts.endProcess(generation)) resetSession()
    }
    state.value = next
    stateAt.value = perfMs()
  }

  /** Calls `cb` for every applied fact batch; returns the unsubscribe. */
  function onFacts(cb: (o: FactObservation) => void): () => void {
    factTaps.add(cb)
    return () => void factTaps.delete(cb)
  }

  function applyEvents(items: Applied[]) {
    const fresh: Diagnostic[] = []
    const appliedPerfMs = factTaps.size > 0 ? perfMs() : 0
    // A frame may already contain events queued ahead of a newer lifecycle
    // marker. Move to the newest scope before applying any facts in it.
    for (const { event, meta } of items) {
      if (combatFacts.acceptProcess(meta.processGeneration)) resetSession()
      const source = event.body.case === 'sourceStarted' ? event.body.value.sourceGeneration : 0n
      const generation = source > meta.sourceWatermark ? source : meta.sourceWatermark
      if (combatFacts.acceptSourceStarted(meta.processGeneration, generation)) {
        captureEnded.value = false
        legacySyntheticActive = false
      }
    }
    for (const { event, meta, arrivedPerfMs } of items) {
      windowEvents += 1
      windowBytes += meta.bytes
      if (!combatFacts.acceptsProcess(meta.processGeneration)) continue
      const body = event.body
      switch (body.case) {
        case 'version':
          version.value = body.value
          break
        case 'diagnostic':
          fresh.push(body.value)
          break
        case 'coreReset':
          coreResets.value = body.value.count
          break
        case 'captureEnded': {
          const { sourceGeneration } = body.value
          const current = combatFacts.sourceGeneration
          const ended = sourceGeneration === 0n
            ? meta.sourceWatermark === current && meta.legacyCaptureEnded
            : combatFacts.endSource(meta.processGeneration, sourceGeneration)
          if (ended) {
            if (sourceGeneration === 0n) combatFacts.beginLegacySource()
            captureEnded.value = true
            legacySyntheticActive = false
          }
          break
        }
        case 'facts': {
          const seqs: bigint[] = []
          factsReceived.value += body.value.facts.length
          for (const fact of body.value.facts) {
            if (fact.sourceGeneration === 0n && fact.body.case === 'synthetic') {
              if (meta.sourceWatermark !== combatFacts.sourceGeneration) continue
              if (!legacySyntheticActive) {
                legacySyntheticActive = true
                captureEnded.value = false
                combatFacts.beginLegacySource()
              }
              seqs.push(fact.body.value.seq)
            } else {
              combatFacts.applyCombatFact(meta.processGeneration, fact)
            }
          }
          if (factTaps.size > 0) {
            const o: FactObservation = {
              seqs,
              bytes: meta.bytes,
              arrivedPerfMs,
              appliedPerfMs,
            }
            for (const cb of factTaps) cb(o)
          }
          break
        }
      }
    }
    if (fresh.length > 0) {
      diagnostics.value = [...fresh.reverse(), ...diagnostics.value].slice(0, MAX_DIAGNOSTICS)
    }
  }

  /** Applies one frame's batch, then gives its bytes back to the core side. */
  function applyAndAck(items: Applied[]) {
    const bytes = items.reduce((sum, i) => sum + i.meta.bytes, 0)
    try {
      applyEvents(items)
    } finally {
      client.ack(bytes).catch((e) => console.error('core_ack failed', e))
    }
  }

  /** One request; `error` is empty unless it was refused or failed. */
  async function ask(body: Parameters<typeof client.request>[0]) {
    try {
      const out = await client.request(body)
      // A code this page does not know is shown as its number.
      const error =
        out?.case === 'error'
          ? `core refused: ${ErrorCode[out.value.code] ?? out.value.code}`
          : ''
      return { out, error }
    } catch (e) {
      return { out: undefined, error: String(e) }
    }
  }

  async function send(body: Parameters<typeof client.request>[0]) {
    lastError.value = (await ask(body)).error
  }

  /** Asks the core for the capture devices. */
  async function listDevices() {
    const { out, error } = await ask({ case: 'listDevices', value: create(ListDevicesSchema) })
    if (out?.case === 'devices') {
      devices.value = out.value.devices
      devicesError.value = ''
    } else {
      devicesError.value = error || 'unexpected answer'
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
      document.removeEventListener('visibilitychange', onVisibility)
      unlisten?.()
      unlisten = null
    }
    try {
      // Subscribe first: events sent before it are lost, but the state can be
      // read afterwards. A state event that lands meanwhile is newer than the read.
      await client.subscribe(
        (event, meta) => enqueue({ event, meta, arrivedPerfMs: perfMs() }),
        // Owed back to the credit gate even though nothing could be shown.
        (bytes) => client.ack(bytes).catch(() => {}),
      )
      if (stale()) return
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

  // Full teardown: stops draining and listening. The core side notices a page
  // that is gone when the next one subscribes.
  function dispose() {
    session += 1
    active = false
    teardown?.()
    teardown = null
  }
  return {
    state,
    stateAt,
    status,
    version,
    diagnostics,
    factsReceived,
    combatFacts,
    captureEnded,
    coreResets,
    eventsPerSec,
    bytesPerSec,
    appDropped,
    interrupted,
    resendError,
    region,
    lastError,
    devices,
    devicesError,
    startLive,
    startRecording,
    startSynthetic,
    listDevices,
    onFacts,
    stop,
    init,
    dispose,
  }
})
