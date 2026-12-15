import { create } from '@bufbuild/protobuf'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ConfigureSchema,
  DiagnosticKind,
  DiagnosticSchema,
  EventSchema,
  HelloSchema,
  Pace,
  Region,
} from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../core'

const client = vi.hoisted(() => ({
  subscribe: vi.fn<() => Promise<void>>(),
  request: vi.fn<(body: { case: string; value: { source?: unknown } }) => Promise<unknown>>(),
  state: vi.fn<() => Promise<unknown>>(),
  onState: vi.fn<() => Promise<() => void>>(),
  ack: vi.fn<(bytes: number) => void>(),
  dataDir: vi.fn<() => Promise<string>>(),
}))
vi.mock('../../core/client', () => client)

const meta = { receivedUnixNs: 0n, forwardedUnixNs: 0n, bytes: 10 }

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
    client.subscribe.mockResolvedValue(undefined)
    client.onState.mockResolvedValue(() => {})
    client.state.mockResolvedValue({ kind: 'Stopped' })
    const store = useCoreStore()
    await store.init()
    expect(client.subscribe.mock.invocationCallOrder[0]!).toBeLessThan(
      client.state.mock.invocationCallOrder[0]!,
    )
    expect(store.state).toEqual({ kind: 'Stopped' })
    store.dispose()
  })
})
