import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { defineStore } from 'pinia'
import { computed, ref, shallowReactive, shallowRef, watch } from 'vue'
import * as client from '../core/client'
import { remote } from '../remote'
import { useRestockReminders } from './restockReminders'
import type { EventMeta, SupervisorState } from '../core/client'
import { CharacterOverview } from '../core/character'
import { CombatFacts } from '../core/combatFacts'
import { FrameQueue, onEachFrame } from '../core/frames'
import type { FactObservation, Level } from '../core/stress'
import {
  CaptureState,
  ConfigureSchema,
  type Diagnostic,
  DiagnosticKind,
  ErrorCode,
  type Device,
  type Event,
  ListDevicesSchema,
  TestDeviceSchema,
  Pace,
  Region,
  StopSchema,
  type VersionStatus,
} from '../proto/gen/mmk_pb'

interface SharedCharacter {
  process: bigint
  source: bigint
  active: boolean
  failed?: boolean
  region?: RegionName
  character: object | null
}

type DiagnosticReport = Diagnostic & { sourceGeneration: bigint }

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
const DEVICE_KEY = 'mmk.device'

function storedRegion(): RegionName {
  return localStorage.getItem(REGION_KEY) === 'JP' ? 'JP' : 'TW'
}

export const useCoreStore = defineStore('core', () => {
  const state = shallowRef<SupervisorState | null>(null)
  const mode = ref<client.LaunchMode | null>(null)
  const starting = ref(false)
  const startupError = ref('')
  // When the current state arrived, on the page clock (performance.now() ms), for
  // the restart countdown.
  const stateAt = ref(0)
  const version = shallowRef<VersionStatus | null>(null)
  const diagnostics = shallowRef<DiagnosticReport[]>([])
  const factsReceived = ref(0)
  const character = shallowReactive(new CharacterOverview())
  const combatFacts = shallowReactive(new CombatFacts())
  // Compare the final scope after a frame, including remote reset + assignment.
  // guildSession advances on every player invalidation, even on same-tick reentry.
  const playerSession = computed(() => [
    combatFacts.processGeneration, combatFacts.sourceGeneration, character.region, character.guildSession,
  ].join('/'))

  // Wall time belongs to this window. Keep it across route changes, outside shared snapshots.
  const missionWallMs = ref(0)
  watch(playerSession, () => { missionWallMs.value = 0 })

  // Window-local plans survive navigation but never enter the shared snapshot.
  const trackedProducts = ref(new Map<string, bigint>())
  const restock = useRestockReminders()
  const trackingSession = ref(0)
  function clearPlan() {
    trackedProducts.value.clear()
    trackingSession.value++
  }
  // Remote snapshots reset and reassign in one frame. Only a local page
  // needs to see every intermediate loss, even between equal snapshots.
  watch([playerSession, () => !!character.inventory?.details], () => {
    clearPlan()
    restock.reset()
  }, { flush: remote ? 'pre' : 'sync' })
  // A new visit revokes consent immediately, even for an unchanged plan
  // and before a replacement inventory or native witness arrives.
  watch(() => character.personalVisit, () => {
    if (restock.visit) trackingSession.value++
    restock.reset()
  }, { flush: 'sync' })
  watch(() => character.ended, ended => { if (ended) restock.reset() }, { flush: 'sync' })
  // A runtime disablement can outlive its entry in the bounded history.
  const disabledModelSource = ref<bigint | null>(null)
  const modelDisabled = computed(() => !!version.value?.disabledModels.length ||
    disabledModelSource.value === combatFacts.sourceGeneration)
  const captureEnded = ref(false)
  const sourceCommands = ref(0)
  let command = 0

  function clearCommandError() {
    ++command
    lastError.value = ''
  }
  // Internal resets of the core process, as the core last counted them.
  const coreResets = ref(0)
  const eventsPerSec = ref(0)
  const bytesPerSec = ref(0)
  const lastError = ref('')
  const captureError = computed(() => startupError.value || lastError.value ||
    (state.value?.kind === 'Running' ? state.value.live_error : null))
  const devices = shallowRef<Device[] | null>(null)
  const devicesError = ref('')
  const preferredDevice = ref('')
  let retryDevice: string | undefined
  let listing = 0
  const region = ref<RegionName>(storedRegion())
  watch(region, (r) => {
    if (mode.value !== 'recording') localStorage.setItem(REGION_KEY, r)
  }, { flush: 'sync' })

  // A Pong can overtake the event queue. Keep its original boundary, even
  // if the corresponding SourceStarted was lost or has yet to arrive.
  const failedSource = ref(0n)
  const sourceFailed = computed(() => failedSource.value > 0n &&
    failedSource.value >= combatFacts.sourceGeneration)

  function failedGeneration(sample: client.StatusView | null) {
    return sample?.state === CaptureState.ERROR || sample?.state === CaptureState.NO_NPCAP
      ? BigInt(sample.failed_source_generation || 0) : 0n
  }

  const status = computed(() => {
    const sample = state.value?.kind === 'Running' &&
      state.value.process_generation === String(combatFacts.processGeneration) ? state.value.status : null
    const failed = failedGeneration(sample)
    return failed && failed < combatFacts.sourceGeneration ? null : sample
  })

  function sharedCharacter(): SharedCharacter {
    const process = combatFacts.processGeneration
    if (sourceFailed.value) {
      return { process, source: failedSource.value, failed: true, active: false, character: null }
    }
    const source = combatFacts.sourceGeneration
    const active = !!source && combatFacts.acceptsProcess(process) && status.value?.state !== CaptureState.IDLE
    return { process, source, active, region: region.value, character: active ? character : null }
  }

  // A temporary absence disables queries but must not erase the ordering
  // boundary. A later poll of the same healthy source may restore it.
  let remoteSource = 0n
  function receiveCharacter(data: SharedCharacter | null) {
    if (data) {
      const { process, source } = data
      if (combatFacts.acceptProcess(process)) {
        remoteSource = 0n
        failedSource.value = 0n
      }
      if (!combatFacts.acceptsProcess(process) || source < remoteSource ||
          (failedSource.value && source <= failedSource.value)) return
      remoteSource = source
      if (data.failed && source) failedSource.value = source
      else if (source > failedSource.value) failedSource.value = 0n
    }
    character.reset()
    if (!data?.active || !data.character || !data.source || sourceFailed.value) {
      combatFacts.resetRemote()
      return
    }
    combatFacts.acceptSourceStarted(data.process, data.source)
    if (data.region) region.value = data.region
    Object.assign(character, data.character)
  }
  // Live capture failures can arrive only as a Pong. Revoke archive access
  // even if queued player facts arrive later, but keep this session's chat.
  watch([status, () => character.guildVisit], ([sample, visit]) => {
    if (visit !== undefined && sample && (sample.error || sample.state === CaptureState.ERROR ||
      sample.state === CaptureState.NO_NPCAP || sample.state === CaptureState.ENDED)) {
      character.guildVisit = undefined
    }
  }, { flush: 'sync' })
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

  // State notices can repeat a Pong. A successful live open invalidates
  // the old source's sample until the next Pong in this process.
  let previousPong = -1

  function acceptLive() {
    const current = state.value
    if (current?.kind !== 'Running') return
    if (current.status) previousPong = current.pongs
    state.value = { ...current, status: null, live_error: null, resend_error: null, interrupted: false }
    captureEnded.value = false
  }

  // These four totals span sources within one process. The displayed
  // sample may be hidden, superseded or stale without resetting a total.
  const noLoss = { app: 0, facts: 0, pending: 0, pcap: 0 }
  let loss = noLoss
  function observeLoss(next: Extract<SupervisorState, { kind: 'Running' }>) {
    const before = loss
    loss = {
      app: Math.max(before.app, next.app_dropped),
      facts: Math.max(before.facts, next.status?.facts_dropped ?? 0),
      pending: Math.max(before.pending, next.status?.pending_dropped ?? 0),
      pcap: Math.max(before.pcap, next.status?.pcap_dropped ?? 0),
    }
    return loss.app > before.app || loss.facts > before.facts ||
      loss.pending > before.pending || loss.pcap > before.pcap
  }

  function resetSession() {
    loss = noLoss
    failedSource.value = 0n
    character.reset()
    previousPong = -1
    clearCommandError()
    version.value = null
    diagnostics.value = []
    disabledModelSource.value = null
    factsReceived.value = 0
    captureEnded.value = false
    legacySyntheticActive = false
    coreResets.value = 0
  }

  function observeFailure(sample: client.StatusView | null) {
    const failed = failedGeneration(sample)
    if (failed <= failedSource.value || failed < combatFacts.sourceGeneration) return
    failedSource.value = failed
    // Retain this source's already visible chat, but revoke archive access.
    const lines = failed === combatFacts.sourceGeneration ? character.guildLines : []
    character.reset()
    character.guildLines = lines
  }

  function setState(next: SupervisorState, drainForLoss?: () => void) {
    if (next.kind === 'Running') {
      const generation = BigInt(next.process_generation)
      if (combatFacts.acceptProcess(generation)) resetSession()
      if (!combatFacts.acceptsProcess(generation)) return
      const lost = observeLoss(next)
      const failed = failedGeneration(next.status)
      if (failed) {
        // Count a late source's drops, but never overwrite the new state
        // or drain a queued newer source for the same loss.
        if (failed < combatFacts.sourceGeneration) return
        observeFailure(next.status)
      } else if (lost && drainForLoss) {
        drainForLoss()
        if (!combatFacts.acceptsProcess(generation)) return
        character.invalidate()
      }
      if (next.pongs <= previousPong) next = { ...next, status: null }
    } else if (next.kind === 'Restarting' || next.kind === 'Stopped' || next.kind === 'Incompatible') {
      const generation = BigInt(next.process_generation)
      if (generation < combatFacts.processGeneration) return
      if (combatFacts.endProcess(generation)) resetSession()
    }
    state.value = next
    stateAt.value = perfMs()
    maybeStart()
  }

  const liveMode = computed(() =>
    mode.value === 'live' || mode.value === 'retry' || mode.value === 'resume',
  )
  const canRetry = computed(() => {
    if (starting.value) return false
    if (startupError.value) return true
    if (!liveMode.value || state.value?.kind !== 'Running') return false
    const capture = status.value?.state
    return !!(
      sourceFailed.value || captureError.value || resendError.value || interrupted.value || captureEnded.value ||
      capture === CaptureState.ERROR || capture === CaptureState.NO_NPCAP || capture === CaptureState.ENDED
    )
  })

  function canStartAutomatically() {
    const capture = status.value?.state
    return !sourceFailed.value && !combatFacts.sourceGeneration && !sourceCommands.value && !interrupted.value &&
      !resendError.value && !captureError.value &&
      (capture === undefined || capture === CaptureState.IDLE || capture === CaptureState.UNSPECIFIED)
  }

  function maybeStart() {
    if (state.value?.kind !== 'Running') return
    if (mode.value === 'retry' && !starting.value && canStartAutomatically()) {
      lastError.value = 'notStarted'
    }
    // Consume startup before awaiting anything. Pongs and process restarts
    // must leave source recovery to the supervisor.
    if (mode.value !== 'live') return
    mode.value = 'resume'
    if (canStartAutomatically()) void beginLive(true)
  }

  async function beginLive(initial: boolean) {
    const mine = session
    starting.value = true
    try {
      await startLive(initial, initial ? undefined : retryDevice)
    } catch (e) {
      if (mine === session) lastError.value = String(e)
    } finally {
      if (mine === session) {
        starting.value = false
        if (lastError.value) mode.value = 'retry'
        if (mode.value === 'retry') maybeStart()
      }
    }
  }

  function retry() {
    if (!canRetry.value) return
    if (startupError.value) return init()
    return beginLive(false)
  }

  /** Calls `cb` for every applied fact batch; returns the unsubscribe. */
  function onFacts(cb: (o: FactObservation) => void): () => void {
    factTaps.add(cb)
    return () => void factTaps.delete(cb)
  }

  function applyEvents(items: Applied[]) {
    const fresh: DiagnosticReport[] = []
    const appliedPerfMs = factTaps.size > 0 ? perfMs() : 0
    // A frame may already contain events queued ahead of a newer lifecycle
    // marker. Move to the newest scope before applying any facts in it.
    for (const { event, meta } of items) {
      if (combatFacts.acceptProcess(meta.processGeneration)) resetSession()
      const source = event.body.case === 'sourceStarted' ? event.body.value.sourceGeneration : 0n
      const generation = source > meta.sourceWatermark ? source : meta.sourceWatermark
      if (combatFacts.acceptSourceStarted(meta.processGeneration, generation)) {
        // SourceStarted may beat the IPC response and invalidate its command.
        if (starting.value && liveMode.value && state.value?.kind === 'Running' &&
          state.value.process_generation === String(meta.processGeneration)) acceptLive()
        if (version.value?.sourceGeneration) version.value = null
        clearCommandError()
        character.reset()
        captureEnded.value = false
        legacySyntheticActive = false
      }
      // The watermark can introduce a generation before its own marker.
      // Bind only that marker, never one from an older queued source.
      if (event.body.case === 'sourceStarted' && !sourceFailed.value &&
          combatFacts.acceptsSource(meta.processGeneration, source)) {
        character.sourceLive ??= event.body.value.liveCapture
      }
      // Apply decisions in marker order. A legacy process report (generation
      // zero) may precede the first marker, but cannot replace a tagged one.
      if (event.body.case === 'version' && combatFacts.acceptsProcess(meta.processGeneration) &&
        event.body.value.sourceGeneration === combatFacts.sourceGeneration) {
        version.value = event.body.value
      }
    }
    for (const { event, meta, arrivedPerfMs } of items) {
      windowEvents += 1
      windowBytes += meta.bytes
      if (!combatFacts.acceptsProcess(meta.processGeneration)) continue
      const body = event.body
      switch (body.case) {
        case 'diagnostic':
          // Keep process history, but only warn about the current source.
          fresh.push({ ...body.value, sourceGeneration: meta.sourceWatermark })
          if (body.value.kind === DiagnosticKind.MODEL_DISABLED &&
            meta.sourceWatermark === combatFacts.sourceGeneration) {
            disabledModelSource.value = meta.sourceWatermark
          }
          break
        case 'coreReset':
          if (meta.sourceWatermark === combatFacts.sourceGeneration) character.invalidate()
          coreResets.value = body.value.count
          break
        case 'captureEnded': {
          const { sourceGeneration } = body.value
          const current = combatFacts.sourceGeneration
          const ended = sourceGeneration === 0n
            ? meta.sourceWatermark === current && meta.legacyCaptureEnded
            : combatFacts.endSource(meta.processGeneration, sourceGeneration)
          if (ended) {
            if (sourceGeneration === 0n) {
              combatFacts.beginLegacySource()
              character.reset()
            }
            if(body.value.recordingEofNs!==undefined)character.sourceMs=body.value.recordingEofNs/1000000n
            character.ended = true
            captureEnded.value = true
            legacySyntheticActive = false
          }
          break
        }
        case 'facts': {
          const seqs: bigint[] = []
          factsReceived.value += body.value.facts.length
          for (const [index, fact] of body.value.facts.entries()) {
            if (fact.sourceGeneration === 0n && fact.body.case === 'synthetic') {
              if (meta.sourceWatermark !== combatFacts.sourceGeneration) continue
              if (!legacySyntheticActive) {
                character.reset()
                legacySyntheticActive = true
                captureEnded.value = false
                combatFacts.beginLegacySource()
              }
              seqs.push(fact.body.value.seq)
            } else {
              if (!sourceFailed.value && combatFacts.acceptsSource(meta.processGeneration, fact.sourceGeneration)) {
                const baseline = character.apply(fact)
                if (baseline?.details) {
                  if (meta.restock?.index === index && meta.connection && meta.restock.visit &&
                    baseline.liveCapture && character.sourceLive !== false && baseline.progress) {
                    if (restock.witness(meta)) trackingSession.value++
                  } else if (!meta.restock || meta.restock.index <= index) {
                    restock.reset()
                  }
                }
              }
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

  function acknowledge(bytes: number, connection?: client.Connection) {
    return connection ? client.ack(bytes, connection) : client.ack(bytes)
  }

  /** Applies one frame's batch, then gives its bytes back to the core side. */
  function applyAndAck(items: Applied[]) {
    const bytes = items.reduce((sum, i) => sum + i.meta.bytes, 0)
    try {
      applyEvents(items)
    } finally {
      acknowledge(bytes, items[0]?.meta.connection).catch((e) => console.error('core_ack failed', e))
    }
  }

  /** One request; `error` is empty unless it was refused or failed. */
  async function ask(body: Parameters<typeof client.request>[0], initialLive = false) {
    try {
      const out = await client.request(body, initialLive)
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

  async function send(body: Parameters<typeof client.request>[0], initialLive = false) {
    const original= combatFacts.sourceGeneration
    const process=state.value?.kind==='Running'?state.value.process_generation:null
    const mine = ++command
    const page = session
    const live = body.case === 'configure' && body.value.source.case === 'live'
    const { error, out } = await ask(body, initialLive)
    if (page !== session) return
    if (mine === command) lastError.value = error || (out?.case === 'ok' ? '' : 'unexpected answer')
    if (out?.case === 'ok') {
      if(body.case==='stop' && original===combatFacts.sourceGeneration && state.value?.kind==='Running' && process===state.value.process_generation){
        character.invalidate()
        character.ended=true
      }
      sourceCommands.value++
      if (live && mine === command) acceptLive()
    } else if (live && mine !== command && !combatFacts.sourceGeneration && !sourceCommands.value) {
      // A process reset invalidated this reply. If the next process is idle,
      // offer manual recovery without starting a second automatic request.
      mode.value = 'retry'
    }
  }

  /** Asks the core for the capture devices. */
  async function listDevices() {
    const id = ++listing
    const { out, error } = await ask({ case: 'listDevices', value: create(ListDevicesSchema) })
    if (id !== listing) return
    if (out?.case === 'devices') {
      devices.value = out.value.devices
      devicesError.value = ''
    } else {
      devices.value = null
      devicesError.value = error || 'unexpected answer'
    }
  }

  async function configure(source: MessageInitShape<typeof ConfigureSchema>['source'], initialLive = false, root = '') {
    const mine = session
    const value = create(ConfigureSchema, {
      source,
      client: { region: Region[region.value], root },
      support: [],
      dataDir: await client.dataDir(),
    })
    if (mine !== session) return
    // A slow directory lookup can span an entire restart or a source change.
    // No request has been submitted yet, so we can still wait for Running.
    if (initialLive) {
      if (state.value?.kind !== 'Running') {
        mode.value = 'live'
        return
      }
      if (!canStartAutomatically()) return
    }
    await send({ case: 'configure', value }, initialLive)
  }

  async function testDevice(name: string) {
    if (!liveMode.value || !name) return false
    const { out } = await ask({ case: 'testDevice', value: create(TestDeviceSchema, { name }) })
    return out?.case === 'ok'
  }

  function applyDevice(name: string) {
    if (!liveMode.value) return false
    try {
      localStorage.setItem(DEVICE_KEY, name)
    } catch {
      return false
    }
    preferredDevice.value = name
    retryDevice = undefined
    return true
  }

  function startLive(initial = false, device = preferredDevice.value) {
    retryDevice = device
    return configure({ case: 'live', value: { device } }, initial)
  }

  function startRecording(path: string, pace: PaceName, root = '') {
    return configure({ case: 'recording', value: { path, pace: Pace[pace] } }, false, root)
  }

  /** Starts the synthetic source; only for the stress test. */
  function startSynthetic(level: Level) {
    // Legacy synthetic runs have no SourceStarted and can end without facts.
    captureEnded.value = false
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
    startupError.value = ''
    const mine = ++session
    const stale = () => session !== mine
    const queue = new FrameQueue<Applied>()
    const flush = () => {
      const items = queue.drain()
      if (items.length > 0) applyAndAck(items)
    }

    // Loss notifications arrive outside the frame queue. Drain older events
    // first so they cannot restore a baseline after it was invalidated.
    const invalidateCharacter = () => {
      flush()
      character.invalidate()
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
      // read afterwards. The state channel and the initial read may race.
      await client.subscribe(
        (event, meta) => {
          if (stale()) {
            acknowledge(meta.bytes, meta.connection).catch(() => {})
            return
          }
          enqueue({ event, meta, arrivedPerfMs: perfMs() })
        },
        // Owed back to the credit gate even though nothing could be shown.
        (bytes, connection) => {
          if (!stale()) invalidateCharacter()
          acknowledge(bytes, connection).catch(() => {})
        },
      )
      if (stale()) return
      let sawEvent = false
      const off = await client.onState((s) => {
        if (stale()) return
        sawEvent = true
        setState(s, flush)
      })
      if (stale()) {
        off()
        return
      }
      unlisten = off
      const current = await client.state()
      if (stale()) return
      if (!sawEvent) setState(current)
      else if (current.kind === 'Running') {
        const notified = state.value
        if (notified?.kind !== 'Running' || notified.process_generation !== current.process_generation) {
          // setState rejects retired processes. A marker may already have
          // advanced the event stream before this process's first sample.
          setState(current)
        } else if (current.pongs > notified.pongs) {
          // Pong order is local to a process. Only a newer sample proves
          // that an increase is a new loss relative to the notification.
          setState(current, flush)
        } else if (combatFacts.acceptsProcess(BigInt(current.process_generation))) {
          // Keep the notification, but never count these same drops again.
          observeLoss(current)
          observeFailure(current.status)
        }
      }
      const launch = await client.launchMode()
      if (stale()) return
      if (!['live', 'stress', 'recording', 'resume', 'retry'].includes(launch)) {
        throw new Error('unknownMode')
      }
      if (launch === 'live' || launch === 'resume' || launch === 'retry') {
        preferredDevice.value = localStorage.getItem(DEVICE_KEY) ?? ''
      }
      mode.value = launch
      maybeStart()
    } catch (e) {
      console.error('core startup failed', e)
      if (!stale()) {
        startupError.value = String(e)
        dispose()
        // If this was an automatic stress run, hand back the error and exit.
        // For ordinary launches the app refuses this command.
        await client.stressFinish(JSON.stringify({ levels: [], error: String(e) })).catch(() => {})
      }
    }
  }

  // Full teardown: stops draining and listening. The core side notices a page
  // that is gone when the next one subscribes.
  function dispose() {
    restock.reset()
    session += 1
    active = false
    starting.value = false
    mode.value = null
    teardown?.()
    teardown = null
  }
  return {
    state,
    stateAt,
    mode,
    liveMode,
    startupError,
    captureError,
    canRetry,
    retry,
    status,
    version,
    diagnostics,
    disabledModelSource,
    modelDisabled,
    factsReceived,
    combatFacts,
    character,
    sourceFailed,
    sharedCharacter,
    receiveCharacter,
    playerSession,
    missionWallMs,
    trackedProducts,
    trackingSession,
    restock,
    captureEnded,
    sourceCommands,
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
    preferredDevice,
    testDevice,
    applyDevice,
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
