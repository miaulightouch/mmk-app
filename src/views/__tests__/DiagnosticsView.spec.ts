import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import type { SupervisorState } from '../../core/client'
import { stressMode } from '../../core/stress'
import {
  DeviceSchema,
  DevicesSchema,
  ErrorCode,
  ErrorSchema,
} from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../../stores/core'
import DiagnosticsView from '../DiagnosticsView.vue'

const client = vi.hoisted(() => ({
  subscribe: vi.fn<() => Promise<void>>(),
  request: vi.fn<() => Promise<unknown>>(),
  state: vi.fn<() => Promise<unknown>>(),
  onState: vi.fn<() => Promise<() => void>>(),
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
    resend_error: null,
    ...over,
  }
}

/** The view over a store whose core is in `state`, read when the page loads. */
async function view(state: SupervisorState) {
  client.state.mockResolvedValue(state)
  const core = useCoreStore()
  await core.init()
  const wrapper = mount(DiagnosticsView, { global: { stubs: { RouterLink: true } } })
  return { wrapper, core }
}

beforeEach(() => {
  localStorage.clear()
  setActivePinia(createPinia())
  vi.resetAllMocks()
  vi.stubGlobal('requestAnimationFrame', () => 1)
  vi.stubGlobal('cancelAnimationFrame', () => {})
  client.subscribe.mockResolvedValue(undefined)
  client.onState.mockResolvedValue(() => {})
  client.ack.mockResolvedValue(undefined)
  stressMode.value = false
})

afterEach(() => vi.unstubAllGlobals())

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
    expect(text.split('core refused: UNSUPPORTED')).toHaveLength(2)
    expect(text).not.toContain('eth0：Ethernet')
  })
})
