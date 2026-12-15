import { create } from '@bufbuild/protobuf'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ConfigureSchema,
  CoreResetSchema,
  DeviceSchema,
  DevicesSchema,
  DiagnosticKind,
  DiagnosticSchema,
  ErrorCode,
  ErrorSchema,
  EventSchema,
  ListDevicesSchema,
  Pace,
  Region,
} from '../../proto/gen/mmk_pb'
import type { EventMeta, SupervisorState } from '../../core/client'
import type { Event as CoreEvent } from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../core'

const client = vi.hoisted(() => ({
  subscribe: vi.fn<
    (on: (e: CoreEvent, m: EventMeta) => void, bad: (bytes: number) => void) => Promise<void>
  >(),
  request: vi.fn<(body: { case: string; value: { source?: unknown } }) => Promise<unknown>>(),
  state: vi.fn<() => Promise<unknown>>(),
  onState: vi.fn<(cb: (s: SupervisorState) => void) => Promise<() => void>>(),
  ack: vi.fn<(bytes: number) => Promise<void>>(),
  dataDir: vi.fn<() => Promise<string>>(),
}))
vi.mock('../../core/client', () => client)

const meta = { bytes: 10 }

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
  client.state.mockResolvedValue({ kind: 'Stopped' })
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

describe('core store', () => {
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
    expect(store.state).toEqual({ kind: 'Stopped' })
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
