import { create } from '@bufbuild/protobuf'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import App from '../../App.vue'
import type { EventMeta, SupervisorState } from '../../core/client'
import { stressMode } from '../../core/stress'
import {
  CaptureState,
  Region,
  DeviceSchema,
  DevicesSchema,
  ErrorCode,
  ErrorSchema,
  EventSchema,
  type Event as CoreEvent,
} from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../../stores/core'
import DiagnosticsView from '../DiagnosticsView.vue'

const client = vi.hoisted(() => ({
  subscribe: vi.fn<(cb: (e: CoreEvent, m: EventMeta) => void) => Promise<void>>(),
  request: vi.fn<() => Promise<unknown>>(),
  state: vi.fn<() => Promise<unknown>>(),
  onState: vi.fn<(cb: (s: SupervisorState) => void) => Promise<() => void>>(),
  launchMode: vi.fn<() => Promise<unknown>>(),
  stressConfig: vi.fn<() => Promise<unknown>>(),
  stressFinish: vi.fn<() => Promise<void>>(),
  ack: vi.fn<() => Promise<void>>(),
  dataDir: vi.fn<() => Promise<string>>(),
}))
vi.mock('../../core/client', () => client)

function running(over: Partial<Extract<SupervisorState, { kind: 'Running' }>> = {}): SupervisorState {
  return {
    kind: 'Running',
    process_generation: '1',
    contract_major: 1,
    core_version: '9.8.7',
    dev_build: false,
    pongs: 0,
    pong_age_ms: null,
    rtt_ms: null,
    status: null,
    app_dropped: 0,
    interrupted: false,
    live_error: null,
    resend_error: null,
    ...over,
  }
}

/** The view over a store whose core is in `state`, read when the page loads. */
async function view(state: SupervisorState) {
  client.launchMode.mockResolvedValue('resume')
  client.state.mockResolvedValue(state)
  const core = useCoreStore()
  await core.init()
  const wrapper = mount(DiagnosticsView, { global: { stubs: { RouterLink: true } } })
  return { wrapper, core }
}

enableAutoUnmount(afterEach)
beforeEach(() => {
  localStorage.clear()
  setActivePinia(createPinia())
  vi.resetAllMocks()
  vi.spyOn(navigator, 'language', 'get').mockReturnValue('zh-TW')
  vi.stubGlobal('requestAnimationFrame', () => 1)
  vi.stubGlobal('cancelAnimationFrame', () => {})
  client.subscribe.mockResolvedValue(undefined)
  client.onState.mockResolvedValue(() => {})
  client.ack.mockResolvedValue(undefined)
  client.dataDir.mockResolvedValue('data-dir')
  client.launchMode.mockResolvedValue('live')
  client.request.mockResolvedValue({ case: 'ok', value: {} })
  client.stressConfig.mockResolvedValue(null)
  client.stressFinish.mockResolvedValue(undefined)
  stressMode.value = false
})

afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })

async function launch(state = running()) {
  client.state.mockResolvedValue(state)
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/', component: { template: '<div />' } },
      { path: '/diagnostics', component: DiagnosticsView },
    ],
  })
  await router.push('/diagnostics')
  const wrapper = mount(App, { global: { plugins: [router] } })
  await flushPromises()
  const retry = () => wrapper.findAll('button').find(b => b.text().includes('重試'))
  return { wrapper, router, retry, core: useCoreStore() }
}

const status = {
  state: CaptureState.RUNNING, error: '', packets: 1, latency_ms: 1, pcap_dropped: 0,
  connections: 0, frames: 0, gaps: 0, resyncs: 0, messages: 0, unreadable: 0,
  unknown_opcodes: 0, facts: 0, facts_dropped: 0, pending_dropped: 0, bytes_out: 0,
  decode_latency: null, output_latency: null,
}

describe('app startup', () => {
  it('shows a pending launch refusal on the reloaded page without automatically retrying', async () => {
    client.launchMode.mockResolvedValue('resume')
    const { wrapper, retry } = await launch()
    const emit = client.onState.mock.calls[0]![0]
    emit(running({ live_error: 'INVALID', status: { ...status, state: CaptureState.IDLE } }))
    await flushPromises()
    expect(wrapper.text()).toContain('INVALID')
    expect(client.request).not.toHaveBeenCalled()
    await retry()!.trigger('click')
    await flushPromises()
    expect(client.request).toHaveBeenCalledTimes(1)
    expect(retry()).toBeUndefined()
  })

  it('keeps a manual retry when a restart races the refusal reply', async () => {
    let reject!: (reason: Error) => void
    client.request.mockReturnValueOnce(new Promise((_, fail) => { reject = fail }))
    const { wrapper, retry } = await launch()
    const emit = client.onState.mock.calls[0]![0]
    emit({
      kind: 'Restarting', process_generation: '1', attempt: 2, next_in_ms: 100,
      reason: 'exited', last_exit: 1, last_stderr: [], interrupted: false,
    })
    reject(new Error('request failed'))
    await flushPromises()
    emit(running({ process_generation: '2', status: { ...status, state: CaptureState.IDLE } }))
    await flushPromises()
    expect(client.request).toHaveBeenCalledTimes(1)
    expect(wrapper.text()).toContain('擷取未啟動')
    expect(retry()).toBeDefined()
  })

  it.each(['reply', 'marker'])('ignores an old NO_NPCAP with %s first and accepts a fresh failure', async first => {
    const { core, retry } = await launch()
    const emit = client.onState.mock.calls[0]![0]
    const failed = { ...status, state: CaptureState.NO_NPCAP }
    emit(running({ pongs: 1, status: failed }))
    let ok!: () => void
    client.request.mockReturnValueOnce(new Promise(resolve => {
      ok = () => resolve({ case: 'ok', value: {} })
    }))
    await nextTick()
    await retry()!.trigger('click')
    if (first === 'reply') ok()
    await flushPromises()
    client.subscribe.mock.calls[0]![0](create(EventSchema, {
      body: { case: 'sourceStarted', value: { sourceGeneration: 2n } },
    }), { bytes: 10, processGeneration: 1n, sourceWatermark: 2n, legacyCaptureEnded: false })
    document.dispatchEvent(new Event('visibilitychange'))
    await nextTick()
    expect(core.combatFacts.sourceGeneration).toBe(2n)
    if (first === 'marker') ok()
    await flushPromises()
    await core.retry()
    expect(client.request).toHaveBeenCalledTimes(2)
    expect(retry()).toBeUndefined()
    emit(running({ pongs: 1, status: failed }))
    await nextTick()
    expect(retry()).toBeUndefined()
    emit(running({ pongs: 2, status: failed }))
    await nextTick()
    expect(retry()).toBeDefined()
  })

  it('starts the default live source once across navigation and reconnects', async () => {
    const { wrapper, router, retry } = await launch()
    expect(client.request).toHaveBeenCalledWith(expect.objectContaining({
      case: 'configure',
      value: expect.objectContaining({
        source: expect.objectContaining({ case: 'live', value: expect.objectContaining({ device: '' }) }),
        client: expect.objectContaining({ region: Region.TW, root: '' }),
        dataDir: 'data-dir',
      }),
    }), true)
    expect(wrapper.text()).not.toMatch(/停止|播放錄檔|FAST|REALTIME|自動即時擷取/)
    expect(wrapper.find('input').exists()).toBe(false)
    expect(retry()).toBeUndefined()
    await wrapper.get('select').setValue('JP')
    expect(localStorage.getItem('mmk.region')).toBe('JP')
    await router.push('/')
    await router.push('/diagnostics')
    const emit = client.onState.mock.calls[0]![0]
    emit({ kind: 'Starting', attempt: 2 })
    emit(running({ process_generation: '2' }))
    await flushPromises()
    expect(client.request).toHaveBeenCalledTimes(1)
    expect(client.subscribe).toHaveBeenCalledTimes(1)
  })

  it('waits for the mode and Running, then uses the stored region', async () => {
    localStorage.setItem('mmk.region', 'JP')
    let ready!: (mode: string) => void
    client.launchMode.mockReturnValue(new Promise(resolve => { ready = resolve }))
    await launch({ kind: 'Starting', attempt: 1 })
    const emit = client.onState.mock.calls[0]![0]
    emit(running())
    await flushPromises()
    expect(client.request).not.toHaveBeenCalled()
    emit({ kind: 'Starting', attempt: 2 })
    ready('live')
    await flushPromises()
    expect(client.request).not.toHaveBeenCalled()
    emit(running({ process_generation: '2' }))
    emit(running({ process_generation: '2', pongs: 1 }))
    await flushPromises()
    expect(client.request).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
      value: expect.objectContaining({ client: expect.objectContaining({ region: Region.JP }) }),
    }), true)
  })

  it.each(['recording', 'resume', 'stress'])('never starts live in %s mode', async mode => {
    client.launchMode.mockResolvedValue(mode)
    const { retry } = await launch()
    expect(client.request).not.toHaveBeenCalled()
    expect(retry()).toBeUndefined()
    expect(client.stressConfig).toHaveBeenCalledTimes(mode === 'stress' ? 1 : 0)
  })

  it.each(['subscribe', 'launchMode'] as const)('requires a successful %s before starting', async step => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    client[step].mockRejectedValueOnce(new Error('unavailable'))
    const { wrapper, retry } = await launch()
    expect(client.request).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('unavailable')
    await retry()!.trigger('click')
    await flushPromises()
    expect(client.request).toHaveBeenCalledTimes(1)
    log.mockRestore()
  })

  it('never treats an unknown mode as a normal launch', async () => {
    client.launchMode.mockResolvedValue('future')
    const { wrapper } = await launch()
    expect(wrapper.text()).toContain('啟動模式')
    expect(client.request).not.toHaveBeenCalled()
  })

  it('leaves an active source alone and offers retry on a capture failure', async () => {
    const { retry } = await launch(running({ status }))
    expect(client.request).not.toHaveBeenCalled()
    expect(retry()).toBeUndefined()
    client.onState.mock.calls[0]![0](running({ status: { ...status, state: CaptureState.NO_NPCAP } }))
    await nextTick()
    expect(retry()).toBeDefined()
    expect(client.request).not.toHaveBeenCalled()
  })

  it('shows a failed configure until an explicit retry with the new region', async () => {
    client.request.mockRejectedValueOnce(new Error('failed configure'))
    const { wrapper, retry } = await launch()
    expect(wrapper.text()).toContain('failed configure')
    client.onState.mock.calls[0]![0](running({ pongs: 2 }))
    await wrapper.get('select').setValue('JP')
    expect(client.request).toHaveBeenCalledTimes(1)
    await retry()!.trigger('click')
    await flushPromises()
    expect(client.request).toHaveBeenLastCalledWith(expect.objectContaining({
      value: expect.objectContaining({ client: expect.objectContaining({ region: Region.JP }) }),
    }), false)
    expect(retry()).toBeUndefined()
  })

  it('still allows a manual retry after the process that refused live restarts', async () => {
    client.request.mockResolvedValueOnce({
      case: 'error', value: create(ErrorSchema, { code: ErrorCode.INVALID }),
    })
    const { retry } = await launch()
    client.onState.mock.calls[0]![0](running({ process_generation: '2' }))
    await flushPromises()
    expect(client.request).toHaveBeenCalledTimes(1)
    expect(retry()).toBeDefined()
  })

  it('keeps a retry available after a reload during supervisor restart', async () => {
    client.launchMode.mockResolvedValue('retry')
    const { retry } = await launch({ kind: 'Starting', attempt: 2 })
    client.onState.mock.calls[0]![0](running({ process_generation: '2' }))
    await flushPromises()
    expect(client.request).not.toHaveBeenCalled()
    expect(retry()).toBeDefined()
  })

  it('rechecks Running when a slow directory lookup crosses a restart', async () => {
    let resolve!: (dir: string) => void
    client.dataDir.mockReturnValue(new Promise(done => { resolve = done }))
    await launch()
    const emit = client.onState.mock.calls[0]![0]
    emit({ kind: 'Starting', attempt: 2 })
    resolve('data-dir')
    await flushPromises()
    expect(client.request).not.toHaveBeenCalled()
    emit(running({ process_generation: '2' }))
    await flushPromises()
    expect(client.request).toHaveBeenCalledTimes(1)
  })

  it('honors a source that appeared while resolving the directory', async () => {
    let resolve!: (dir: string) => void
    client.dataDir.mockReturnValue(new Promise(done => { resolve = done }))
    const { core } = await launch()
    core.combatFacts.acceptSourceStarted(1n, 4n)
    resolve('data-dir')
    await flushPromises()
    expect(client.request).not.toHaveBeenCalled()
  })

  it('handles a directory failure without sending a request', async () => {
    client.dataDir.mockRejectedValueOnce(new Error('no data directory'))
    const { wrapper, retry } = await launch()
    expect(wrapper.text()).toContain('no data directory')
    expect(client.request).not.toHaveBeenCalled()
    expect(retry()).toBeDefined()
  })
})

describe('DiagnosticsView', () => {
  it('shows the hello fields and the notices from the running state', async () => {
    const { wrapper } = await view(running({ interrupted: true, resend_error: 'INVALID' }))
    const text = wrapper.text()
    expect(text).toContain('9.8.7')
    expect(text).toContain('合約 1')
    expect(text).toContain('被中斷')
    expect(text).toContain('INVALID')
    // The version is shown in one place.
    expect(text.split('9.8.7')).toHaveLength(2)
  })

  it('shows why the core restarted and how many internal resets it had', async () => {
    const { wrapper } = await view({
      kind: 'Restarting',
      process_generation: '1',
      attempt: 2,
      next_in_ms: 500,
      reason: 'pong_timeout',
      last_exit: null,
      last_stderr: [],
      interrupted: false,
    })
    const text = wrapper.text()
    expect(text).toContain('Pong 逾時')
    expect(text).toContain('核心內部重置次數：0')
  })

  it('shows the fact list only for a stress run', async () => {
    const { wrapper } = await view(running())
    expect(wrapper.text()).not.toContain('壓力測試')
    stressMode.value = true
    await nextTick()
    expect(wrapper.text()).toContain('壓力測試')
    // The run is automatic: there are no controls to start one.
    expect(wrapper.find('input[type=number]').exists()).toBe(false)
  })

  it('loads the local adapter before the first live request', async () => {
    localStorage.setItem('mmk.device', 'eth0')
    const { core } = await launch()
    await flushPromises()
    expect(core.preferredDevice).toBe('eth0')
    expect(client.request).toHaveBeenCalledWith(expect.objectContaining({
      case: 'configure',
      value: expect.objectContaining({
        source: expect.objectContaining({ case: 'live', value: expect.objectContaining({ device: 'eth0' }) }),
      }),
    }), true)
  })

  it('lists devices when asked, and shows a failure once', async () => {
    const { wrapper } = await view(running())
    const button = wrapper.findAll('button').find((b) => b.text() === '列出裝置')!
    client.request.mockResolvedValue({
      case: 'devices',
      value: create(DevicesSchema, {
        devices: [create(DeviceSchema, { name: 'eth0', description: 'Ethernet' })],
      }),
    })
    await button.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('eth0：Ethernet')
    client.request.mockResolvedValue({
      case: 'error',
      value: create(ErrorSchema, { code: ErrorCode.UNSUPPORTED }),
    })
    await button.trigger('click')
    await flushPromises()
    const text = wrapper.text()
    expect(text.split('核心拒絕請求：UNSUPPORTED')).toHaveLength(2)
    expect(text).not.toContain('eth0：Ethernet')
  })
})

it('shows the terminal state without the underlying file error', async () => {
  const { wrapper, core } = await view(running({ status: {
    ...status, state: CaptureState.ERROR, failed_source_generation: '1', error: 'private-file',
  } }))
  expect(wrapper.text()).toContain('ERROR')
  expect(wrapper.text()).not.toContain('private-file')
  core.dispose()
})
