import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  CaptureState,
  EntityAction,
  EntityKind,
  ConfigureSchema,
  CoreResetSchema,
  DeviceSchema,
  DevicesSchema,
  DiagnosticKind,
  DiagnosticSchema,
  ErrorCode,
  ErrorSchema,
  EventSchema,
  FactSchema,
  ListDevicesSchema,
  Pace,
  Region,
  VersionState,
  type Fact,
} from '../../proto/gen/mmk_pb'
import type { EventMeta, SupervisorState } from '../../core/client'
import { CombatFacts, MAX_RECENT_COMBAT_EVENTS, MAX_RECENT_HITS } from '../../core/combatFacts'
import type { FactObservation } from '../../core/stress'
import type { Event as CoreEvent } from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../core'
import { serialize, deserialize } from '../../remote'

const client = vi.hoisted(() => ({
  subscribe: vi.fn<
    (on: (e: CoreEvent, m: EventMeta) => void, bad: (bytes: number) => void) => Promise<void>
  >(),
  request: vi.fn<(body: { case: string; value: { source?: unknown } }) => Promise<unknown>>(),
  state: vi.fn<() => Promise<unknown>>(),
  onState: vi.fn<(cb: (s: SupervisorState) => void) => Promise<() => void>>(),
  ack: vi.fn<(bytes: number) => Promise<void>>(),
  launchMode: async () => 'recording',
  stressFinish: async () => {},
  dataDir: vi.fn<() => Promise<string>>(),
}))
vi.mock('../../core/client', () => client)

const meta = { bytes: 10, processGeneration: 1n, sourceWatermark: 0n, legacyCaptureEnded: false }

function diagnostic(model: number) {
  return {
    event: create(EventSchema, {
      body: {
        case: 'diagnostic',
        value: create(DiagnosticSchema, { kind: DiagnosticKind.UNREADABLE, model }),
      },
    }),
    meta,
  }
}

function restarting(interrupted = false): SupervisorState {
  return {
    kind: 'Restarting',
    process_generation: '1',
    attempt: 2,
    next_in_ms: 500,
    reason: 'exited',
    last_exit: 1,
    last_stderr: [],
    interrupted,
  }
}

function running(interrupted = false): SupervisorState {
  return {
    kind: 'Running',
    process_generation: '2',
    contract_major: 1,
    core_version: '1.2.3',
    dev_build: false,
    pongs: 0,
    pong_age_ms: null,
    rtt_ms: null,
    status: null,
    app_dropped: 0,
    interrupted,
    resend_error: null,
    live_error: null,
  }
}

type OnEvent = (e: CoreEvent, m: EventMeta) => void
let push: OnEvent
let undecodable: (bytes: number) => void
let emitState: (s: SupervisorState) => void

function hidden(value: boolean) {
  Object.defineProperty(document, 'hidden', { configurable: true, get: () => value })
}

beforeEach(() => {
  localStorage.clear()
  setActivePinia(createPinia())
  vi.resetAllMocks()
  // A frame callback that never fires, and a hidden window: events are then
  // applied from the message path, once per microtask.
  vi.stubGlobal('requestAnimationFrame', () => 1)
  vi.stubGlobal('cancelAnimationFrame', () => {})
  hidden(true)
  client.dataDir.mockResolvedValue('data-dir')
  client.ack.mockResolvedValue(undefined)
  client.subscribe.mockImplementation((on, bad) => {
    push = on
    undecodable = bad
    return Promise.resolve()
  })
  client.onState.mockImplementation((cb) => {
    emitState = cb
    return Promise.resolve(() => {})
  })
  client.state.mockResolvedValue({ kind: 'Stopped', process_generation: '0' })
  client.request.mockResolvedValue({ case: 'ok', value: {} })
})

afterEach(() => {
  vi.unstubAllGlobals()
  hidden(false)
})

/** A store that is listening, with the core's events and states ready to push. */
async function listening() {
  const store = useCoreStore()
  await store.init()
  return store
}

async function deliver(...items: { event: CoreEvent; meta: EventMeta }[]) {
  for (const i of items) push(i.event, i.meta)
  await Promise.resolve()
}

function sourceEvent(processGeneration: bigint, body: MessageInitShape<typeof EventSchema>) {
  return { event: create(EventSchema, body), meta: { ...meta, processGeneration } }
}

function started(processGeneration: bigint, sourceGeneration: bigint) {
  return sourceEvent(processGeneration, { body: { case: 'sourceStarted', value: { sourceGeneration } } })
}

function ended(processGeneration: bigint, sourceGeneration: bigint) {
  return sourceEvent(processGeneration, { body: { case: 'captureEnded', value: { sourceGeneration } } })
}

function facts(processGeneration: bigint, ...facts: Fact[]) {
  return sourceEvent(processGeneration, { body: { case: 'facts', value: { facts } } })
}

function hit(sourceGeneration: bigint, revision: number, countable = true) {
  return create(FactSchema, {
    sourceGeneration,
    tsNs: 123n,
    body: { case: 'hit', value: { hitId: 1n, revision, countable, damage: countable ? 15n : undefined } },
  })
}

describe('core store', () => {
  it('ignores_old_session_facts_and_capture_ended', async () => {
    const store = await listening()
    await deliver(started(1n, 1n), facts(1n, hit(1n, 1)))
    await deliver(started(1n, 2n), ended(1n, 1n), facts(1n, hit(1n, 2)), facts(1n, hit(2n, 1)))
    expect(store.captureEnded).toBe(false)
    expect([...store.combatFacts.hits.values()]).toEqual([hit(2n, 1)])
    await deliver(started(1n, 3n), ended(1n, 2n), facts(1n, hit(2n, 2)), facts(1n, hit(3n, 1)))
    expect(store.captureEnded).toBe(false)
    expect([...store.combatFacts.hits.values()]).toEqual([hit(3n, 1)])
    emitState(restarting())
    await deliver(started(1n, 4n), facts(1n, hit(4n, 1)))
    expect(store.combatFacts.hits.size).toBe(0)
    await deliver(started(2n, 3n), ended(1n, 3n), facts(1n, hit(3n, 3)), facts(2n, hit(3n, 1)))
    expect(store.captureEnded).toBe(false)
    expect([...store.combatFacts.hits.values()]).toEqual([hit(3n, 1)])
    await deliver(ended(2n, 3n), started(2n, 3n), facts(2n, hit(3n, 2)))
    expect(store.captureEnded).toBe(true)
    expect([...store.combatFacts.hits.values()]).toEqual([hit(3n, 1)])
    expect(client.ack.mock.calls.map(([bytes]) => bytes)).toEqual([20, 40, 40, 20, 40, 30])
    store.dispose()
  })

  it('applies_only_newest_hit_revision', async () => {
    const store = await listening()
    await deliver(started(1n, 1n), facts(1n, hit(1n, 2), hit(1n, 1), hit(1n, 2, false)))
    expect([...store.combatFacts.hits.values()]).toEqual([hit(1n, 2)])
    await deliver(facts(1n, hit(1n, 3, false)))
    expect([...store.combatFacts.hits.values()]).toEqual([hit(1n, 3, false)])
    store.dispose()
  })

  it('resumes from the authoritative source marker when it subscribed after the start', async () => {
    const store = await listening()
    const zone = create(FactSchema, {
      sourceGeneration: 9n,
      body: { case: 'zone', value: { zoneGeneration: 1n } },
    })
    const cast = create(FactSchema, {
      sourceGeneration: 9n,
      body: { case: 'skillCast', value: { casterInstanceId: 3n, skillId: 5n } },
    })
    const batch = facts(1n, hit(8n, 3), hit(9n, 2), zone, cast)
    batch.meta.sourceWatermark = 9n
    await deliver(batch)
    expect([...store.combatFacts.hits.values()]).toEqual([hit(9n, 2)])
    expect(store.combatFacts.events).toEqual([zone, cast])
    expect(client.ack).toHaveBeenCalledWith(batch.meta.bytes)
    store.dispose()
  })

  it('ignores a zero-generation end during a tagged capture and still handles legacy synthetic', async () => {
    const store = await listening()
    const synthetic = create(FactSchema, { body: { case: 'synthetic', value: { seq: 4n } } })
    const observe = vi.fn<(observation: FactObservation) => void>()
    store.onFacts(observe)
    await deliver(started(1n, 1n), ended(1n, 0n), facts(1n, hit(1n, 1)))
    expect(store.captureEnded).toBe(false)
    const legacy = facts(1n, synthetic)
    legacy.meta.sourceWatermark = 1n
    const legacyEnd = ended(1n, 0n)
    legacyEnd.meta.sourceWatermark = 1n
    legacyEnd.meta.legacyCaptureEnded = true
    await deliver(legacy, legacyEnd)
    expect(observe).toHaveBeenLastCalledWith(expect.objectContaining({ seqs: [4n] }))
    expect(store.captureEnded).toBe(true)
    await deliver(started(1n, 2n), legacyEnd, facts(1n, hit(2n, 1)))
    expect(store.captureEnded).toBe(false)
    expect([...store.combatFacts.hits.values()]).toEqual([hit(2n, 1)])
    store.dispose()
  })

  it('accepts a native-validated synthetic end without receiving any synthetic facts', async () => {
    const store = await listening()
    await deliver(started(1n, 1n), facts(1n, hit(1n, 1)))
    const legacyEnd = ended(1n, 0n)
    legacyEnd.meta.sourceWatermark = 1n
    await deliver(legacyEnd)
    expect(store.captureEnded).toBe(false)
    await deliver({ ...legacyEnd, meta: { ...legacyEnd.meta, legacyCaptureEnded: true } })
    expect(store.captureEnded).toBe(true)
    expect(store.combatFacts.hits.size).toBe(0)
    await deliver(started(1n, 2n), legacyEnd, facts(1n, hit(2n, 1)))
    expect(store.captureEnded).toBe(false)
    store.dispose()
  })

  it('ignores a terminal state snapshot for an older process', async () => {
    let reply: (s: unknown) => void = () => {}
    client.state.mockReturnValue(new Promise((resolve) => (reply = resolve)))
    const store = useCoreStore()
    const init = store.init()
    await vi.waitFor(() => expect(client.state).toHaveBeenCalled())
    await deliver(started(2n, 1n), facts(2n, hit(1n, 1)))
    reply({ kind: 'Stopped', process_generation: '1' })
    await init
    expect([...store.combatFacts.hits.values()]).toEqual([hit(1n, 1)])
    store.dispose()
  })

  it('character facts do not evict combat events', () => {
    const combatFacts = new CombatFacts()
    combatFacts.acceptSourceStarted(1n, 1n)
    const firstCombatEvent = create(FactSchema, {
      sourceGeneration: 1n,
      body: { case: 'zone', value: { zoneGeneration: 1n } },
    })
    expect(combatFacts.applyCombatFact(1n, firstCombatEvent)).toBe(true)
    for (let i = 0; i <= MAX_RECENT_COMBAT_EVENTS; i += 1) {
      const position = create(FactSchema, {
        sourceGeneration: 1n,
        body: { case: 'characterPosition', value: { instanceId: BigInt(i + 1), x: i, y: 0 } },
      })
      expect(combatFacts.applyCombatFact(1n, position)).toBe(false)
      const roster = create(FactSchema, {
        sourceGeneration: 1n,
        body: {
          case: 'partyRoster',
          value: {
            zoneGeneration: 1n,
            localCharacterId: 'self',
            change: { case: 'snapshot', value: { characterIds: [] } },
          },
        },
      })
      expect(combatFacts.applyCombatFact(1n, roster)).toBe(false)
    }
    expect(combatFacts.events).toHaveLength(1)
    expect(combatFacts.events).toEqual([firstCombatEvent])
  })

  it('keeps recent events in arrival order across overflow and clears them on source change', () => {
    const model = new CombatFacts()
    model.acceptSourceStarted(1n, 1n)
    const events = Array.from({ length: MAX_RECENT_COMBAT_EVENTS * 2 + 3 }, (_, i) =>
      create(FactSchema, {
        sourceGeneration: 1n,
        body: { case: 'zone', value: { zoneGeneration: BigInt(i) } },
      }),
    )
    expect(model.events).toEqual([])
    for (const event of events) model.applyCombatFact(1n, event)
    expect(model.events).toEqual(events.slice(-MAX_RECENT_COMBAT_EVENTS))
    model.acceptSourceStarted(1n, 2n)
    expect(model.events).toEqual([])
  })

  it('bounds recent facts and can re-establish an evicted hit from its complete revision', () => {
    const model = new CombatFacts()
    expect(model.acceptSourceStarted(1n, 1n)).toBe(true)
    for (let id = 1; id <= MAX_RECENT_HITS + 1; id += 1) {
      const fact = hit(1n, 1)
      if (fact.body.case === 'hit') fact.body.value.hitId = BigInt(id)
      model.applyCombatFact(1n, fact)
    }
    const zone = create(FactSchema, {
      sourceGeneration: 1n,
      body: { case: 'zone', value: { zoneGeneration: 1n } },
    })
    for (let i = 0; i <= MAX_RECENT_COMBAT_EVENTS; i += 1) model.applyCombatFact(1n, zone)
    expect(model.events).toHaveLength(MAX_RECENT_COMBAT_EVENTS)
    expect(model.hits.has(1n)).toBe(false)
    expect(model.applyCombatFact(1n, hit(1n, 2, false))).toBe(true)
    expect(model.applyCombatFact(1n, hit(1n, 1))).toBe(false)
    expect(model.hits.size).toBe(MAX_RECENT_HITS)
    expect(model.hits.get(1n)).toEqual(hit(1n, 2, false))
  })

  it('keeps the newest 100 diagnostics, newest first', async () => {
    const store = await listening()
    await deliver(...Array.from({ length: 101 }, (_, i) => diagnostic(i)))
    expect(store.diagnostics).toHaveLength(100)
    expect(store.diagnostics[0]!.model).toBe(100)
    expect(store.diagnostics[99]!.model).toBe(1)
    store.dispose()
  })

  it('has the hello fields from the state even when the page subscribed after the hello', async () => {
    // The hello event went out before the page listened; the state carries it.
    client.state.mockResolvedValue(running())
    const store = await listening()
    expect(store.state).toMatchObject({
      kind: 'Running',
      contract_major: 1,
      core_version: '1.2.3',
      dev_build: false,
    })
    store.dispose()
  })

  it('shows the core reset count the core last sent', async () => {
    const store = await listening()
    const reset = (count: number) => ({
      event: create(EventSchema, {
        body: { case: 'coreReset', value: create(CoreResetSchema, { count }) },
      }),
      meta,
    })
    await deliver(reset(1), reset(3))
    expect(store.coreResets).toBe(3)
    store.dispose()
  })

  it('tests a device independently and keeps local and one-off choices for live retries', async () => {
    const store = await listening()
    expect(await store.testDevice('eth0')).toBe(false)
    expect(client.request).not.toHaveBeenCalled()
    store.mode = 'resume'
    emitState(running())
    expect(await store.testDevice('eth0')).toBe(true)
    expect(client.request.mock.calls[0]![0]).toMatchObject({ case: 'testDevice', value: { name: 'eth0' } })
    expect(store.sourceCommands).toBe(0)
    expect(store.applyDevice('eth0')).toBe(true)
    expect(client.request).toHaveBeenCalledTimes(1)
    const configured = (device: string) => expect(client.request.mock.calls.at(-1)![0].value.source)
      .toMatchObject({ case: 'live', value: { device } })
    await store.startLive(true)
    configured('eth0')
    await store.startLive(false, 'eth1')
    store.lastError = 'failed'
    await store.retry()
    configured('eth1')
    expect(store.preferredDevice).toBe('eth0')
    store.applyDevice('')
    store.lastError = 'failed'
    await store.retry()
    configured('')
    store.dispose()
  })

  it('lists the devices the core reports', async () => {
    client.request.mockResolvedValue({
      case: 'devices',
      value: create(DevicesSchema, {
        devices: [create(DeviceSchema, { name: 'eth0', description: 'Ethernet' })],
      }),
    })
    const store = useCoreStore()
    await store.listDevices()
    expect(client.request.mock.calls[0]![0]).toEqual({
      case: 'listDevices',
      value: create(ListDevicesSchema),
    })
    expect(store.devices?.map((d) => d.name)).toEqual(['eth0'])
    expect(store.devicesError).toBe('')
  })

  it('shows why listing the devices failed, once', async () => {
    client.request.mockResolvedValue({
      case: 'error',
      value: create(ErrorSchema, { code: ErrorCode.UNSUPPORTED }),
    })
    const store = useCoreStore()
    await store.listDevices()
    expect(store.devices).toBeNull()
    expect(store.devicesError).toContain('UNSUPPORTED')
    // The page's other error line is for the other buttons.
    expect(store.lastError).toBe('')
    client.request.mockRejectedValue(new Error('no core'))
    await store.listDevices()
    expect(store.devicesError).toContain('no core')
  })

  it('names an error code it does not know by its number', async () => {
    client.request.mockResolvedValue({
      case: 'error',
      value: create(ErrorSchema, { code: 99 as ErrorCode }),
    })
    const store = useCoreStore()
    await store.stop()
    expect(store.lastError).toBe('core refused: 99')
  })

  it('reads and writes the region in localStorage', () => {
    expect(useCoreStore().region).toBe('TW')
    localStorage.setItem('mmk.region', 'JP')
    setActivePinia(createPinia())
    const store = useCoreStore()
    expect(store.region).toBe('JP')
    store.region = 'TW'
    expect(localStorage.getItem('mmk.region')).toBe('TW')
  })

  it('startLive sends a live Configure with the client and data directory', async () => {
    const store = useCoreStore()
    await store.startLive()
    expect(client.request).toHaveBeenCalledTimes(1)
    const body = client.request.mock.calls[0]![0]
    expect(body.case).toBe('configure')
    expect(body.value).toEqual(
      create(ConfigureSchema, {
        source: { case: 'live', value: { device: '' } },
        client: { region: Region.TW, root: '' },
        support: [],
        dataDir: 'data-dir',
      }),
    )
  })

  it('startRecording sends the path and pace', async () => {
    const store = useCoreStore()
    await store.startRecording('a.rec', 'FAST')
    const body = client.request.mock.calls[0]![0]
    expect(body.value.source).toEqual({
      case: 'recording',
      value: expect.objectContaining({ path: 'a.rec', pace: Pace.FAST }),
    })
  })

  it('stop sends Stop', async () => {
    await useCoreStore().stop()
    expect(client.request.mock.calls[0]![0].case).toBe('stop')
  })

  it('resets the per-session views when the core restarts', async () => {
    const store = await listening()
    await deliver(diagnostic(1))
    expect(store.diagnostics).toHaveLength(1)
    emitState(restarting())
    expect(store.diagnostics).toHaveLength(0)
    expect(store.coreResets).toBe(0)
    store.dispose()
  })

  it('acknowledges the payload bytes of each applied batch', async () => {
    const store = await listening()
    await deliver(diagnostic(1), diagnostic(2))
    expect(client.ack).toHaveBeenCalledWith(20)
    expect(store.diagnostics).toHaveLength(2)
    store.dispose()
  })

  it('subscribes before it reads the state', async () => {
    const store = await listening()
    expect(client.subscribe.mock.invocationCallOrder[0]!).toBeLessThan(
      client.state.mock.invocationCallOrder[0]!,
    )
    expect(store.state).toEqual({ kind: 'Stopped', process_generation: '0' })
    store.dispose()
  })

  it('records when a Restarting state arrived', async () => {
    const store = await listening()
    const before = performance.now()
    emitState(restarting())
    expect(store.stateAt).toBeGreaterThanOrEqual(before)
    store.dispose()
  })

  it('shows a restart countdown that a system clock step cannot move', async () => {
    const store = await listening()
    const realNow = Date.now
    const before = performance.now()
    Date.now = () => realNow() - 5000
    try {
      emitState(restarting())
    } finally {
      Date.now = realNow
    }
    expect(store.stateAt).toBeGreaterThanOrEqual(before)
    expect(store.stateAt).toBeLessThan(before + 1000)
    store.dispose()
  })

  it('carries the interrupted notice in both states it can appear in', async () => {
    const store = await listening()
    expect(store.interrupted).toBe(false)
    emitState(restarting(true))
    expect(store.interrupted).toBe(true)
    emitState(running(true))
    expect(store.interrupted).toBe(true)
    emitState(running())
    expect(store.interrupted).toBe(false)
    store.dispose()
  })

  it('shows the error the restarted core gave to the resent configure', async () => {
    const store = await listening()
    expect(store.resendError).toBeNull()
    emitState({ ...(running() as Extract<SupervisorState, { kind: 'Running' }>), resend_error: 'INVALID' })
    expect(store.resendError).toBe('INVALID')
    store.dispose()
  })
})

describe('core store subscription lifetime', () => {
  it('flushes what is queued when the window becomes visible', async () => {
    hidden(false)
    const store = await listening()
    push(diagnostic(7).event, meta)
    await Promise.resolve()
    expect(store.diagnostics).toHaveLength(0)
    document.dispatchEvent(new Event('visibilitychange'))
    expect(store.diagnostics).toHaveLength(1)
    expect(client.ack).toHaveBeenCalledWith(10)
    store.dispose()
  })

  it('applies and acks from the message path while the window is hidden', async () => {
    const store = await listening()
    await deliver(diagnostic(7), diagnostic(7))
    expect(store.diagnostics).toHaveLength(2)
    expect(client.ack).toHaveBeenCalledTimes(1)
    expect(client.ack).toHaveBeenCalledWith(20)
    store.dispose()
  })

  it('init runs once', async () => {
    const store = await listening()
    await store.init()
    expect(client.subscribe).toHaveBeenCalledTimes(1)
    store.dispose()
  })

  it('a dispose while subscribing registers nothing', async () => {
    const store = useCoreStore()
    const starting = store.init()
    store.dispose()
    await starting
    expect(client.onState).not.toHaveBeenCalled()
  })

  it('a dispose while listening for state drops the listener', async () => {
    const off = vi.fn<() => void>()
    let resolveOff: (f: () => void) => void = () => {}
    client.onState.mockReturnValue(new Promise((r) => (resolveOff = r)))
    const store = useCoreStore()
    const starting = store.init()
    await vi.waitFor(() => expect(client.onState).toHaveBeenCalled())
    store.dispose()
    resolveOff(off)
    await starting
    expect(off).toHaveBeenCalled()
    expect(client.state).not.toHaveBeenCalled()
  })

  it('logs a rejected subscribe', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    client.subscribe.mockRejectedValue(new Error('no'))
    const store = useCoreStore()
    await store.init()
    expect(log).toHaveBeenCalled()
    log.mockRestore()
  })

  it('acks an undecodable event', async () => {
    const store = await listening()
    undecodable(33)
    expect(client.ack).toHaveBeenCalledWith(33)
    store.dispose()
  })
})

it('keeps process diagnostics on both sides of a marker but clears stale command errors', async () => {
  const store = await listening()
  await deliver(started(1n, 1n))
  store.lastError = 'old error'
  await deliver(
    { ...diagnostic(5), meta: { ...meta, sourceWatermark: 1n } },
    started(1n, 2n),
    { ...diagnostic(7), meta: { ...meta, sourceWatermark: 2n } },
  )
  expect(store.diagnostics.map(d => d.model)).toEqual([7, 5])
  expect(store.lastError).toBe('')
  store.dispose()
})

it('retains an ended recording if the next configuration fails', async () => {
  const store = await listening()
  await deliver(started(1n, 1n), ended(1n, 1n))
  client.request.mockRejectedValue(new Error('failed'))
  await store.startRecording('invalid', 'FAST')
  expect(store.captureEnded).toBe(true)
  expect(store.lastError).toContain('failed')
  store.dispose()
})

function version(sourceGeneration: bigint, state = VersionState.VERIFIED) {
  const item = sourceEvent(1n, { body: { case: 'version', value: { sourceGeneration, state } } })
  item.meta.sourceWatermark = sourceGeneration
  return item
}

function disabled(sourceWatermark: bigint) {
  const item = sourceEvent(1n, { body: { case: 'diagnostic', value: { kind: DiagnosticKind.MODEL_DISABLED } } })
  item.meta.sourceWatermark = sourceWatermark
  return item
}

it('clears a tagged decision only on a new source and keeps the ended source available', async () => {
  const store = await listening()
  await deliver(started(1n, 1n), version(1n, VersionState.PROTOCOL_DISABLED), ended(1n, 1n))
  expect(store.version?.state).toBe(VersionState.PROTOCOL_DISABLED)
  await deliver(started(1n, 2n))
  expect(store.version).toBeNull()
  await deliver(version(2n))
  expect(store.version?.state).toBe(VersionState.VERIFIED)
  store.dispose()
})

it('rejects stale decisions even when forwarded with the newest source watermark', async () => {
  const store = await listening()
  const stale = version(1n, VersionState.PROTOCOL_DISABLED)
  stale.meta.sourceWatermark = 2n
  await deliver(started(1n, 1n), started(1n, 2n), version(2n), stale)
  expect(store.version?.state).toBe(VersionState.VERIFIED)
  await deliver(stale, version(0n, VersionState.PROTOCOL_DISABLED))
  expect(store.version?.state).toBe(VersionState.VERIFIED)
  await deliver(disabled(3n))
  expect(store.version).toBeNull()
  store.dispose()
})

it('keeps disabled model reports in process history without warning about an earlier source', async () => {
  const store = await listening()
  await deliver(started(1n, 1n), disabled(1n))
  expect(store.modelDisabled).toBe(true)
  await deliver(disabled(1n), started(1n, 2n), version(2n))
  expect(store.modelDisabled).toBe(false)
  await deliver(disabled(1n))
  expect(store.modelDisabled).toBe(false)
  expect(store.diagnostics).toHaveLength(3)
  await deliver(disabled(2n))
  expect(store.modelDisabled).toBe(true)
  await deliver(...Array.from({ length: 100 }, (_, i) => diagnostic(i)))
  expect(store.modelDisabled).toBe(true)
  emitState(restarting())
  expect(store.modelDisabled).toBe(false)
  store.dispose()
})

it('preserves a legacy process report sent before the first marker in the same frame', async () => {
  const store = await listening()
  await deliver(version(0n, VersionState.PROTOCOL_DISABLED), started(1n, 1n))
  expect(store.version?.sourceGeneration).toBe(0n)
  await deliver(version(1n))
  expect(store.version?.state).toBe(VersionState.VERIFIED)
  store.dispose()
})

it('retains a version delivered before SourceStarted until a process change', async () => {
  const store = await listening()
  await deliver(sourceEvent(1n, { body: { case: 'version', value: { disabledModels: [22] } } }))
  await deliver(started(1n, 1n))
  expect(store.version?.disabledModels).toEqual([22])
  emitState(restarting())
  expect(store.version).toBeNull()
  store.dispose()
})

it('rearms end notifications for consecutive synthetic runs without facts', async () => {
  const store = await listening()
  const finish = ended(1n, 0n)
  finish.meta.legacyCaptureEnded = true
  await deliver(finish)
  expect(store.captureEnded).toBe(true)
  await store.startSynthetic({ factsPerSec: 1, factBytes: 10, seconds: 1 })
  expect(store.captureEnded).toBe(false)
  await deliver(finish)
  expect(store.captureEnded).toBe(true)
  store.dispose()
})

it('revokes guild history on a capture error without a drop or end, including queued facts', async () => {
  const store = await listening()
  store.mode = 'resume'
  const current = running()
  if (current.kind !== 'Running') throw new Error('expected running supervisor')
  const status = {
    state: CaptureState.RUNNING, error: '', packets: 1, latency_ms: 1, pcap_dropped: 0,
    connections: 1, frames: 1, gaps: 0, resyncs: 0, messages: 1, unreadable: 0, unknown_opcodes: 0,
    facts: 1, facts_dropped: 0, pending_dropped: 0, bytes_out: 0, decode_latency: null, output_latency: null,
  }
  emitState({ ...current, pongs: 1, status })
  const source = { sourceGeneration: 1n, region: Region.TW, sourceZone: 3n }
  const actor = { instanceId: 1n, characterId: 'actor' }
  const local = (accountId?: string) => create(FactSchema, {
    ...source, accountId, body: { case: 'entity', value: {
      ...actor, kind: EntityKind.PLAYER, action: EntityAction.UPSERT, isLocal: true,
    } },
  })
  await deliver(started(2n, 1n), facts(2n,
    create(FactSchema, { ...source, body: { case: 'zone', value: { zoneGeneration: 3n, zoneId: 4n } } }),
    local(), local('first'),
    create(FactSchema, { ...source, accountId: 'first', body: { case: 'inventory', value: {
      ...actor, guildLine: 'example', liveCapture: true,
    } } }),
  ))
  expect(store.character.guildVisit).toBe(3n)
  const queued = facts(2n, local('first'))
  push(queued.event, queued.meta)
  emitState({ ...current, pongs: 2, status: { ...status, state: CaptureState.ERROR } })
  expect(store.character.guildVisit).toBeUndefined()
  await Promise.resolve()
  expect(store.character.guildVisit).toBeUndefined()
  expect(store.captureEnded).toBe(false)
  expect(store.character.guildLines).toHaveLength(1)
  store.dispose()
})

it('scopes the full snapshot timestamp to the current account and source', async () => {
  const store = await listening()
  const sourceMs = 1700000000000n
  const actor = { instanceId: 1n, characterId: 'self' }
  const scope = (sourceGeneration: bigint, region: Region, accountId: string, offset: bigint, gold: bigint) => {
    const context = { sourceGeneration, region, accountId, tsNs: sourceMs * 1000000n + offset }
    return facts(1n,
      create(FactSchema, { ...context, body: { case: 'entity', value: {
        ...actor, isLocal: true, action: EntityAction.UPSERT, kind: EntityKind.PLAYER,
      } } }),
      create(FactSchema, { ...context, body: { case: 'inventory', value: {
        ...actor, sourceMs, gold, progress: {},
      } } }))
  }
  const gold = () => store.character.inventory?.gold
  await deliver(started(1n, 1n), scope(1n, Region.TW, 'a', 4n, 4n), scope(1n, Region.TW, 'a', 2n, 2n))
  expect(gold()).toBe(4n)
  await deliver(scope(1n, Region.TW, 'b', 2n, 6n))
  expect(gold()).toBe(6n)
  await deliver(started(1n, 2n), scope(2n, Region.JP, 'b', 1n, 7n), scope(1n, Region.TW, 'a', 5n, 8n))
  expect(gold()).toBe(7n)
  store.dispose()
})

it('isolates the personal job reset by source, visit, account and EOF', async () => {
  const store = await listening()
  const now = 1700000000000n
  const actor = { instanceId: 1n, characterId: 'self' }
  const scope = { sourceGeneration: 2n, sourceZone: 3n, accountId: 'first', region: Region.TW, tsNs: now * 1000000n }
  const local = create(FactSchema, { ...scope, body: { case: 'entity', value: {
    ...actor, isLocal: true, action: EntityAction.UPSERT, kind: EntityKind.PLAYER,
  } } })
  const data = (jobResetUpdate: boolean, jobReset: bigint, patch = {}) => create(FactSchema, {
    ...scope, ...patch, body: { case: 'inventory', value: { ...actor, sourceMs: now, jobResetUpdate, progress: { jobReset } } },
  })
  const read = () => store.character.inventory?.progress?.jobReset
  await deliver(started(1n, 1n), started(1n, 2n), facts(1n,
    create(FactSchema, { ...scope, body: { case: 'zone', value: { zoneGeneration: 3n } } }),
    local, data(false, now + 1n), data(true, now + 2n, { sourceGeneration: 1n }),
    data(true, now + 2n, { sourceZone: 2n }), data(true, now + 2n, { accountId: 'late' })))
  expect(read()).toBe(now + 1n)
  await deliver(facts(1n, data(true, now + 3n)), sourceEvent(1n, { body: {
    case: 'captureEnded', value: { sourceGeneration: 2n, recordingEofNs: (now + 4n) * 1000000n },
  } }), facts(1n, data(true, now + 5n)))
  expect(read()).toBe(now + 3n)
  expect(store.character.missionSourceMs).toBe(now + 4n)
  await deliver(started(1n, 3n), facts(1n, local, data(true, now + 6n)))
  expect(read()).toBeUndefined()
  store.dispose()
})

it.each([[-1n, 0n], [5n, 5n]])('uses replay EOF for missions without going back across a reset (%s)', async (offset, advance) => {
  const store = await listening()
  const now = 1700000000000n
  const event = create(FactSchema, {
    region: Region.TW, sourceGeneration: 1n, tsNs: now * 1000000n,
    body: { case: 'zone', value: { zoneGeneration: 1n } },
  })
  await deliver(started(1n, 1n), facts(1n, event), sourceEvent(1n, { body: {
    case: 'captureEnded', value: { sourceGeneration: 1n, recordingEofNs: (now + offset) * 1000000n },
  } }))
  expect(store.character.missionSourceMs).toBe(now + advance)
  expect(store.character.sourceMs).toBe(now + offset)
  await deliver(started(1n, 2n), facts(1n, event))
  expect(store.character.missionSourceMs).toBe(0n)
  store.dispose()
})

it('scopes the live mission clock to the current process and source, independently of inventory rows', async () => {
  const store = useCoreStore()
  store.combatFacts.acceptSourceStarted(1n, 1n)
  await Promise.resolve()
  store.missionWallMs = 1700000000000
  store.combatFacts.acceptSourceStarted(1n, 1n)
  await Promise.resolve()
  expect(store.missionWallMs).toBe(1700000000000)
  store.combatFacts.acceptSourceStarted(1n, 2n)
  await Promise.resolve()
  expect(store.missionWallMs).toBe(0)
  store.missionWallMs = 1700000000000
  store.combatFacts.acceptSourceStarted(2n, 2n)
  await Promise.resolve()
  expect(store.missionWallMs).toBe(0)
})

function fault(source: string, state = CaptureState.ERROR, process = '2'): SupervisorState {
  const current = running()
  if (current.kind !== 'Running') throw new Error('expected running supervisor')
  const status = {
    failed_source_generation: source, state, error: 'internal', packets: 1, latency_ms: 1, pcap_dropped: 0,
    connections: 1, frames: 1, gaps: 0, resyncs: 0, messages: 1, unreadable: 0, unknown_opcodes: 0,
    facts: 1, facts_dropped: 0, pending_dropped: 0, bytes_out: 0, decode_latency: null, output_latency: null,
  }
  return { ...current, process_generation: process, pongs: 1, status }
}

function personal(sourceGeneration: bigint) {
  const who = { instanceId: 1n, characterId: 'local' }
  const source = { sourceGeneration, region: Region.TW, sourceZone: 3n }
  return facts(2n,
    create(FactSchema, { ...source, body: { case: 'entity', value: {
      ...who, kind: EntityKind.PLAYER, isLocal: true, action: EntityAction.UPSERT,
    } } }),
    create(FactSchema, { ...source, body: { case: 'inventory', value: {
      ...who, details: { rows: [] }, progress: { daily: [{ key: 17n }] },
    } } }),
    create(FactSchema, { ...source, body: { case: 'characterPosition', value: {
      instanceId: 1n, x: 1, y: 2,
    } } }),
  )
}

it('one tagged error seals the player before queued facts without ending combat', async () => {
  const store = await listening()
  await deliver(started(2n, 1n), personal(1n), facts(2n, hit(1n, 1)))
  expect(store.character.inventory?.progress?.daily).toHaveLength(1)
  store.trackedProducts.set('item', 3n)
  store.character.guildLines = [{ ms: 1n, text: 'session' }]
  const queued = personal(1n)
  push(queued.event, queued.meta)
  emitState(fault('1'))
  expect(store.character.confirmed).toBe(false)
  await deliver(started(2n, 1n), personal(1n))
  expect(store.character.inventory).toBeUndefined()
  expect(store.character.position).toBeUndefined()
  expect(store.trackedProducts.size).toBe(0)
  expect(store.character.guildLines).toHaveLength(1)
  expect(store.combatFacts.hits.size).toBe(1)
  expect(store.captureEnded).toBe(false)
  await deliver(started(2n, 2n), personal(2n))
  emitState(fault('1'))
  emitState(fault('2', CaptureState.ERROR, '1'))
  expect(store.character.confirmed).toBe(true)
  store.dispose()
})

it('remembers failure before a missing start and after resubscription', async () => {
  client.state.mockResolvedValue(fault('2', CaptureState.NO_NPCAP))
  const store = await listening()
  await deliver({ ...personal(2n), meta: { ...meta, processGeneration: 2n, sourceWatermark: 2n } })
  expect(store.character.confirmed).toBe(false)
  store.dispose()
  await store.init()
  await deliver(started(2n, 2n), personal(2n))
  expect(store.character.confirmed).toBe(false)
  await deliver(personal(2n), started(2n, 3n), personal(3n))
  expect(store.character.confirmed).toBe(true)
  store.dispose()
})

it('keeps normal EOF, refused changes, warnings and untagged errors distinct', async () => {
  const store = await listening()
  await deliver(started(2n, 1n), personal(1n))
  for (const state of [CaptureState.RUNNING, CaptureState.IDLE, CaptureState.ERROR]) {
    emitState(fault('0', state))
    expect(store.character.confirmed).toBe(true)
  }
  client.request.mockResolvedValue({ case: 'error', value: { code: ErrorCode.INVALID } })
  await store.startRecording('missing', 'FAST')
  expect(store.character.confirmed).toBe(true)
  await deliver(ended(2n, 1n))
  expect(store.character.ended).toBe(true)
  expect(store.character.confirmed).toBe(true)
  store.dispose()
})

it('rejects stale snapshots before replacing the player, while allowing healthy same-source refreshes', async () => {
  const store = await listening()
  const update = (process: bigint, source: bigint, value: bigint, active = true, failed = false, eof = false) =>
    store.receiveCharacter({ process, source, region: process === 2n ? 'TW' : 'JP', active, failed,
      character: { instanceId: value, sourceMs: value, ended: eof } })
  update(1n, 2n, 1n)
  update(1n, 2n, 2n)
  expect(store.character.sourceMs).toBe(2n)
  update(1n, 1n, 5n, false, true)
  expect(store.character.sourceMs).toBe(2n)
  update(2n, 1n, 3n)
  update(1n, 2n, 8n)
  update(1n, 0n, 0n, false)
  expect(store.character.sourceMs).toBe(3n)
  expect(store.region).toBe('TW')
  store.receiveCharacter(null)
  expect(store.character.confirmed).toBe(false)
  expect(store.combatFacts.sourceActive).toBe(false)
  update(1n, 2n, 8n)
  expect(store.character.confirmed).toBe(false)
  update(2n, 1n, 4n)
  expect(store.character.sourceMs).toBe(4n)
  update(2n, 1n, 5n, false)
  expect(store.character.confirmed).toBe(false)
  update(2n, 1n, 6n)
  expect(store.character.confirmed).toBe(true)
  update(2n, 1n, 7n, false, true)
  store.receiveCharacter(null)
  update(2n, 1n, 9n)
  expect(store.sourceFailed).toBe(true)
  expect(store.character.confirmed).toBe(false)
  update(2n, 2n, 10n, true, false, true)
  expect(store.character.ended).toBe(true)
  expect(store.character.sourceMs).toBe(10n)
  expect(store.sourceFailed).toBe(false)
  store.dispose()
})

it('publishes the original failed generation without player data even before the marker', async () => {
  const store = await listening()
  await deliver(started(2n, 1n), personal(1n))
  emitState(fault('2'))
  expect(store.sharedCharacter()).toEqual({ process: 2n, source: 2n, failed: true, active: false, character: null })
  await deliver(started(2n, 2n), personal(2n))
  expect(store.character.confirmed).toBe(false)
  await deliver(started(2n, 3n), personal(3n), ended(2n, 3n))
  expect(store.sharedCharacter()).toMatchObject({ source: 3n, active: true, character: { ended: true } })
  store.dispose()
})

it('a late loss counter on a fault cannot clear a queued newer player', async () => {
  const store = await listening()
  await deliver(started(2n, 1n), personal(1n))
  for (const event of [started(2n, 2n), personal(2n)]) push(event.event, event.meta)
  const failed = fault('1')
  if (failed.kind !== 'Running') throw new Error('expected running supervisor')
  emitState({ ...failed, app_dropped: 1 })
  await Promise.resolve()
  expect(store.character.confirmed).toBe(true)
  expect(store.sourceFailed).toBe(false)
  store.dispose()
})

it('a previous subscriber cannot revoke a replacement session', async () => {
  const store = await listening()
  const old = emitState
  store.dispose()
  await store.init()
  await deliver(started(2n, 2n), personal(2n))
  old(fault('2'))
  expect(store.character.confirmed).toBe(true)
  store.dispose()
})

it('does not lose a terminal snapshot when another state arrives during subscription', async () => {
  client.state.mockImplementationOnce(async () => {
    emitState(running())
    return fault('1')
  })
  const store = await listening()
  await deliver(started(2n, 1n), personal(1n))
  expect(store.sourceFailed).toBe(true)
  expect(store.character.confirmed).toBe(false)
  store.dispose()
})

it('accepts a terminal snapshot for the next process even after an older state event', async () => {
  client.state.mockImplementationOnce(async () => {
    emitState(sample('app_dropped', 0, '0', '1'))
    return fault('1')
  })
  const store = await listening()
  expect(store.combatFacts.processGeneration).toBe(2n)
  await deliver(started(2n, 1n), personal(1n))
  expect(store.sourceFailed).toBe(true)
  expect(store.character.confirmed).toBe(false)
  await deliver(started(2n, 2n), personal(2n))
  expect(store.sourceFailed).toBe(false)
  expect(store.character.confirmed).toBe(true)
  store.dispose()
})

type Counter = 'app_dropped' | 'facts_dropped' | 'pending_dropped' | 'pcap_dropped'

function sample(counter: Counter, count: number, failed = '0', process = '2') {
  const state = fault(failed, failed === '0' ? CaptureState.RUNNING : CaptureState.ERROR, process)
  if (state.kind !== 'Running' || !state.status) throw new Error('expected sample')
  if (counter === 'app_dropped') state.app_dropped = count
  else state.status[counter] = count
  return state
}

it.each(['app_dropped', 'facts_dropped', 'pending_dropped', 'pcap_dropped'] as const)(
  'keeps monotonic loss counts across late failures and null samples (%s)', async counter => {
    const store = await listening()
    emitState(sample(counter, 0))
    await deliver(started(2n, 2n), personal(2n))
    const healthy = store.state
    emitState(sample(counter, 3, '1'))
    expect(store.state).toBe(healthy)
    expect(store.character.confirmed).toBe(true)
    emitState(sample(counter, 3))
    expect(store.character.confirmed).toBe(true)
    emitState(running())
    emitState(sample(counter, 1, '1'))
    emitState(sample(counter, 3))
    expect(store.character.confirmed).toBe(true)
    emitState(sample(counter, 4))
    expect(store.character.confirmed).toBe(false)
    store.dispose()
  },
)

it('excludes previous process counters before and after a restart', async () => {
  const store = await listening()
  emitState(sample('app_dropped', 9, '1', '1'))
  await deliver(started(2n, 1n), personal(1n))
  emitState(sample('app_dropped', 10, '1', '1'))
  expect(store.character.confirmed).toBe(true)
  emitState(sample('app_dropped', 1))
  expect(store.character.confirmed).toBe(false)
  store.dispose()
})

it('absorbs loss in a same-process terminal snapshot without overwriting a newer event', async () => {
  const newest = sample('app_dropped', 0)
  client.state.mockImplementationOnce(async () => {
    emitState(newest)
    return sample('app_dropped', 1, '1')
  })
  const store = await listening()
  expect(store.state).toEqual(newest)
  await deliver(started(2n, 2n), personal(2n))
  emitState(sample('app_dropped', 1))
  expect(store.character.confirmed).toBe(true)
  store.dispose()
})

it.each(['app_dropped', 'facts_dropped', 'pending_dropped', 'pcap_dropped'] as const)(
  'uses the healthy subscription baseline from the next process after a failure (%s)', async counter => {
    const current = sample(counter, 1)
    client.state.mockImplementationOnce(async () => {
      emitState(sample(counter, 7, '1', '1'))
      return current
    })
    const store = await listening()
    expect(store.state).toEqual(current)
    expect(store.sourceFailed).toBe(false)
    await deliver(started(2n, 1n), personal(1n))
    emitState({ ...sample(counter, 1), pongs: 2 })
    expect(store.character.confirmed).toBe(true)
    emitState({ ...sample(counter, 2), pongs: 3 })
    expect(store.character.confirmed).toBe(false)
    store.dispose()
  },
)

it.each([
  ['healthy old process', '1', '0', false],
  ['old failure followed by new marker', '1', '1', true],
  ['same process old failure', '2', '1', false],
  ['same process healthy event', '2', '0', false],
] as const)('records the healthy subscription baseline after %s', async (_, process, failure, marker) => {
  const current = { ...sample('app_dropped', 1), pongs: 2 }
  client.state.mockImplementationOnce(async () => {
    emitState(sample('app_dropped', 0, failure, process))
    if (marker) await deliver(started(2n, 1n))
    return current
  })
  const store = await listening()
  expect(store.state).toMatchObject({ process_generation: '2' })
  await deliver(started(2n, 2n), personal(2n))
  emitState({ ...sample('app_dropped', 1), pongs: 3 })
  expect(store.character.confirmed).toBe(true)
  emitState({ ...sample('app_dropped', 2), pongs: 4 })
  expect(store.character.confirmed).toBe(false)
  store.dispose()
})

it.each(['1', '2'])('a healthy subscription snapshot from P%s cannot roll back newer P2', async process => {
  const newest = { ...sample('app_dropped', 2), pongs: 3 }
  client.state.mockImplementationOnce(async () => {
    emitState(newest)
    return sample('app_dropped', process === '1' ? 7 : 1, '0', process)
  })
  const store = await listening()
  expect(store.state).toEqual(newest)
  await deliver(started(2n, 2n), personal(2n))
  emitState({ ...sample('app_dropped', 2), pongs: 4 })
  expect(store.character.confirmed).toBe(true)
  emitState({ ...sample('app_dropped', 3), pongs: 5 })
  expect(store.character.confirmed).toBe(false)
  store.dispose()
})

it('a newer healthy subscription sample still invalidates an already observed player on fresh loss', async () => {
  client.state.mockImplementationOnce(async () => {
    emitState(sample('app_dropped', 0))
    await deliver(started(2n, 1n), personal(1n))
    return { ...sample('app_dropped', 1), pongs: 2 }
  })
  const store = await listening()
  expect(store.character.confirmed).toBe(false)
  await deliver(personal(1n))
  emitState({ ...sample('app_dropped', 1), pongs: 3 })
  expect(store.character.confirmed).toBe(true)
  store.dispose()
})

it.each([1, 3])('does not retract a player for an unordered healthy subscription snapshot at Pong %i', async pongs => {
  const newest = { ...sample('facts_dropped', 0), pongs: 3 }
  client.state.mockImplementationOnce(async () => {
    emitState(newest)
    await deliver(started(2n, 2n), personal(2n))
    return { ...sample('facts_dropped', 1), pongs }
  })
  const store = await listening()
  expect(store.state).toEqual(newest)
  expect(store.character.confirmed).toBe(true)
  emitState({ ...sample('facts_dropped', 1), pongs: 4 })
  expect(store.character.confirmed).toBe(true)
  emitState({ ...sample('facts_dropped', 2), pongs: 5 })
  expect(store.character.confirmed).toBe(false)
  store.dispose()
})

it('binds the clock to the matching process and start marker, including shared and legacy snapshots', async () => {
  const store = await listening()
  const marker = (process: bigint, sourceGeneration: bigint, liveCapture: boolean) =>
    sourceEvent(process, { body: { case: 'sourceStarted', value: { sourceGeneration, liveCapture } } })
  await deliver(marker(1n, 1n, true))
  expect(store.character.sourceLive).toBe(true)
  store.character.invalidate()
  expect(store.character.sourceLive).toBe(true)
  const live = deserialize(serialize(store.sharedCharacter()))
  await deliver(marker(1n, 2n, false), marker(1n, 1n, true))
  expect(store.character.sourceLive).toBe(false)
  const replay = deserialize(serialize(store.sharedCharacter()))
  await deliver(started(2n, 1n), marker(1n, 3n, true))
  expect(store.character.sourceLive).toBeUndefined()
  const remote = useCoreStore(createPinia())
  remote.receiveCharacter(live)
  expect(remote.character.sourceLive).toBe(true)
  remote.receiveCharacter(replay)
  remote.receiveCharacter(live)
  expect(remote.character.sourceLive).toBe(false)
  remote.receiveCharacter({ process: 2n, source: 1n, active: true, character: {} })
  expect(remote.character.sourceLive).toBeUndefined()
  remote.receiveCharacter(null)
  expect(remote.character.sourceLive).toBeUndefined()
  store.dispose()
})
