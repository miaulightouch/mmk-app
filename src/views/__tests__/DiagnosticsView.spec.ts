import { mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { stressMode } from '../../core/stress'
import { useCoreStore } from '../../stores/core'
import DiagnosticsView from '../DiagnosticsView.vue'

vi.mock('../../core/client', () => ({}))

function view() {
  return mount(DiagnosticsView, { global: { stubs: { RouterLink: true } } })
}

beforeEach(() => {
  localStorage.clear()
  setActivePinia(createPinia())
  stressMode.value = false
})

describe('DiagnosticsView', () => {
  it('shows the hello fields from the running state', async () => {
    const core = useCoreStore()
    core.setState({
      kind: 'Running',
      contract_major: 1,
      core_version: '9.8.7',
      dev_build: false,
      pongs: 0,
      pong_age_ms: null,
      rtt_ms: null,
      status: null,
      app_dropped: 0,
      interrupted: true,
    })
    const text = view().text()
    expect(text).toContain('contract 1')
    expect(text).toContain('9.8.7')
    expect(text).toContain('被中斷')
  })

  it('shows why the core restarted and how many internal resets it had', () => {
    const core = useCoreStore()
    core.setState({
      kind: 'Restarting',
      attempt: 2,
      next_in_ms: 500,
      reason: 'pong_timeout',
      last_exit: null,
      last_stderr: [],
      interrupted: false,
    })
    const text = view().text()
    expect(text).toContain('Pong 逾時')
    expect(text).toContain('核心內部重置次數：0')
  })

  it('shows the stress panel only for a stress run', async () => {
    const wrapper = view()
    expect(wrapper.text()).not.toContain('壓力測試')
    stressMode.value = true
    await nextTick()
    expect(wrapper.text()).toContain('壓力測試')
  })

  it('lists devices and shows a failure', async () => {
    const core = useCoreStore()
    core.devices = [{ name: 'eth0', description: 'Ethernet', loopback: false } as never]
    const wrapper = view()
    expect(wrapper.text()).toContain('eth0：Ethernet')
    core.devicesError = 'core refused: UNSUPPORTED'
    await nextTick()
    expect(wrapper.text()).toContain('core refused: UNSUPPORTED')
    expect(wrapper.text()).not.toContain('eth0：Ethernet')
  })
})