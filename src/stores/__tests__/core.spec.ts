import { create } from '@bufbuild/protobuf'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ConfigureSchema,
  DiagnosticKind,
  DiagnosticSchema,
  EventSchema,
  HelloSchema,
  Pace,
  Region,
} from '../../proto/gen/mmk_pb'
import type { EventMeta } from '../../core/client'
import type { Event as CoreEvent } from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../core'

const client = vi.hoisted(() => ({
  subscribe: vi.fn<
    (on: (e: CoreEvent, m: EventMeta) => void, bad?: (bytes: number) => void) => Promise<void>
  >(),
  request: vi.fn<(body: { case: string; value: { source?: unknown } }) => Promise<unknown>>(),
  state: vi.fn<() => Promise<unknown>>(),
  onState: vi.fn<() => Promise<() => void>>(),
  ack: vi.fn<(bytes: number) => Promise<void>>(),
  unsubscribe: vi.fn<() => Promise<void>>(),
  dataDir: vi.fn<() => Promise<string>>(),
  appClock: vi.fn<() => Promise<string>>(),
}))
vi.mock('../../core/client', () => client)

const meta = { receivedUnixNs: 0n, forwardedMonoNs: 0n, clockSuspect: false, bytes: 10 }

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

beforeEach(() => {
  localStorage.clear()
  setActivePinia(createPinia())
  vi.resetAllMocks()
  client.dataDir.mockResolvedValue('data-dir')
  client.appClock.mockResolvedValue('1000000000')
  client.ack.mockResolvedValue(undefined)
  client.unsubscribe.mockResolvedValue(undefined)
  client.subscribe.mockResolvedValue(undefined)
  client.onState.mockResolvedValue(() => {})
  client.state.mockResolvedValue({ kind: 'Stopped' })
  client.request.mockResolvedValue({ case: 'ok', value: {} })
})

describe('core store', () => {
  it('keeps the newest 100 diagnostics, newest first', () => {
    const store = useCoreStore()
    store.applyEvents(Array.from({ length: 101 }, (_, i) => diagnostic(i)))
    expect(store.diagnostics).toHaveLength(100)
    expect(store.diagnostics[0]!.model).toBe(100)
    expect(store.diagnostics[99]!.model).toBe(1)
  })

  it('keeps the hello', () => {
    const store = useCoreStore()
    store.applyEvents([
      {
        event: create(EventSchema, {
          body: { case: 'hello', value: create(HelloSchema, { coreVersion: 'x' }) },
        }),
        meta,
      },
    ])
    expect(store.hello?.coreVersion).toBe('x')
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

  it('resets the per-session views when the core restarts', () => {
    const store = useCoreStore()
    store.applyEvents([diagnostic(1)])
    store.setState({
      kind: 'Restarting',
      attempt: 2,
      next_in_ms: 500,
      last_exit: 1,
      last_stderr: [],
      interrupted: false,
    })
    expect(store.diagnostics).toHaveLength(0)
    expect(store.hello).toBeNull()
  })

  it('acknowledges the payload bytes of each applied batch', () => {
    const store = useCoreStore()
    store.applyAndAck([diagnostic(1), diagnostic(2)])
    expect(client.ack).toHaveBeenCalledWith(20)
    expect(store.diagnostics).toHaveLength(2)
  })

  it('subscribes before it reads the state', async () => {
    const store = useCoreStore()
    await store.init()
    expect(client.subscribe.mock.invocationCallOrder[0]!).toBeLessThan(
      client.state.mock.invocationCallOrder[0]!,
    )
    expect(store.state).toEqual({ kind: 'Stopped' })
    store.dispose()
  })

  it('records when a Restarting state arrived', () => {
    const store = useCoreStore()
    const before = performance.now()
    store.setState({
      kind: 'Restarting',
      attempt: 2,
      next_in_ms: 500,
      last_exit: 1,
      last_stderr: [],
      interrupted: false,
    })
    expect(store.stateAt).toBeGreaterThanOrEqual(before)
  })
  it('lines the clocks up again when the number of clock steps changes', () => {
    const store = useCoreStore()
    const running = (steps: number) => ({
      kind: 'Running' as const,
      core_version: 'v',
      dev_build: false,
      last_pong_ms: null,
      pong_age_ms: null,
      rtt_ms: null,
      status: null,
      app_dropped: 0,
      clock_steps: steps,
    })
    store.setState(running(0))
    const first = client.appClock.mock.calls.length
    expect(first).toBe(1)
    store.setState(running(0))
    expect(client.appClock.mock.calls.length).toBe(first)
    store.setState(running(1))
    expect(client.appClock.mock.calls.length).toBe(first + 1)
  })

  it('shows a restart countdown that a system clock step cannot move', () => {
    const store = useCoreStore()
    const realNow = Date.now
    const before = performance.now()
    Date.now = () => realNow() - 5000
    store.setState({
      kind: 'Restarting',
      attempt: 2,
      next_in_ms: 500,
      last_exit: 1,
      last_stderr: [],
      interrupted: false,
    })
    Date.now = realNow
    expect(store.stateAt).toBeGreaterThanOrEqual(before)
    expect(store.stateAt).toBeLessThan(before + 1000)
  })
})

describe('core store subscription lifetime', () => {
  type OnEvent = (e: CoreEvent, m: EventMeta) => void
  let push: OnEvent
  let undecodable: (bytes: number) => void

  function hidden(value: boolean) {
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => value })
  }

  beforeEach(() => {
    // A frame callback that never fires, as in a hidden window.
    vi.stubGlobal('requestAnimationFrame', () => 1)
    vi.stubGlobal('cancelAnimationFrame', () => {})
    client.subscribe.mockImplementation((on, bad) => {
      push = on
      undecodable = bad!
      return Promise.resolve()
    })
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    hidden(false)
  })

  const sample = () => diagnostic(7)

  it('applies and acks from the message path while the window is hidden', async () => {
    hidden(true)
    const store = useCoreStore()
    await store.init()
    push(sample().event, sample().meta)
    push(sample().event, sample().meta)
    await Promise.resolve()
    expect(store.diagnostics).toHaveLength(2)
    expect(client.ack).toHaveBeenCalledTimes(1)
    expect(client.ack).toHaveBeenCalledWith(20)
    store.dispose()
  })

  it('flushes what is queued when the window becomes visible', async () => {
    hidden(false)
    const store = useCoreStore()
    await store.init()
    push(sample().event, sample().meta)
    await Promise.resolve()
    expect(store.diagnostics).toHaveLength(0)
    document.dispatchEvent(new Event('visibilitychange'))
    expect(store.diagnostics).toHaveLength(1)
    expect(client.ack).toHaveBeenCalledWith(10)
    store.dispose()
  })

  it('init runs once and dispose tells the core side nobody listens', async () => {
    const store = useCoreStore()
    await store.init()
    await store.init()
    expect(client.subscribe).toHaveBeenCalledTimes(1)
    store.dispose()
    expect(client.unsubscribe).toHaveBeenCalledTimes(1)
  })

  it('a dispose while subscribing registers nothing and unsubscribes again', async () => {
    const store = useCoreStore()
    const starting = store.init()
    store.dispose()
    await starting
    expect(client.onState).not.toHaveBeenCalled()
    expect(client.unsubscribe).toHaveBeenCalledTimes(2)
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

  it('logs a rejected subscribe and tears down', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    client.subscribe.mockRejectedValue(new Error('no'))
    const store = useCoreStore()
    await store.init()
    expect(log).toHaveBeenCalled()
    expect(client.unsubscribe).toHaveBeenCalled()
    log.mockRestore()
  })

  it('acks an undecodable event and counts it', async () => {
    const store = useCoreStore()
    await store.init()
    undecodable(33)
    expect(client.ack).toHaveBeenCalledWith(33)
    expect(store.undecodable).toBe(1)
    store.dispose()
  })
})
