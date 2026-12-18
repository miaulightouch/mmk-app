import { vi, it, expect } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { useSettingsStore } from '../../stores/settings'
import { useCoreStore } from '../../stores/core'
import * as ipc from '../../remote'
import App from '../../App.vue'

it.each(['afterCheck', 'afterPoll', 'quiet', 'expire', 'visibility', 'cancel', 'policy'])(
  'keeps processing independent of stale restock display (%s)', async kind => {
    const until = 1797804000000
    vi.useFakeTimers({ toFake: ['Date', 'setTimeout','clearTimeout'] })
    vi.setSystemTime(until - 500)
    setActivePinia(createPinia())
    const core = useCoreStore()
    vi.spyOn(core, 'init').mockResolvedValue()
    vi.spyOn(useSettingsStore(), 'init').mockResolvedValue()
    const reload = vi.spyOn(useSettingsStore(), 'reload').mockResolvedValue()
    core.restock.witness({ bytes: 2, processGeneration: 1n, sourceWatermark: 2n, legacyCaptureEnded: false,
      connection: { page: 1, subscription: 2 }, restock: { index: 0, visit: 1n } })
    let release!: (value: unknown) => void
    const held = new Promise(done => { release = done })
    const check = { enabled: kind !== 'policy', policy: kind === 'policy' ? 1 : 0, until: kind === 'quiet' ? null : until }
    const notices = ['work', 'restock']
    vi.spyOn(ipc, 'invoke').mockImplementation(async cmd => {
      if (cmd === 'restock_apply') return true
      if (cmd === 'active_reminders') return kind === 'afterCheck' ? notices : held
      if (cmd === 'restock_check') return kind === 'afterCheck' ? held : check
      return 0
    })
    core.restock.replace(['1'], 5n)
    await flushPromises()
    const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/', component: { render: () => null } }] })
    const view = mount(App, { global: { plugins: [router] } })
    try {
      await flushPromises()
      if (kind === 'afterCheck') expect(view.findAll('.work-notice > div')).toHaveLength(1)
      if (kind === 'afterPoll' || kind === 'afterCheck') vi.setSystemTime(until)
      if (kind === 'visibility') {
        document.dispatchEvent(new Event('visibilitychange'))
        document.dispatchEvent(new Event('visibilitychange'))
      }
      if (kind === 'cancel') core.restock.replace([])
      release(kind === 'afterCheck' ? check : notices)
      await flushPromises()
      if (kind === 'expire') {
        expect(view.findAll('.work-notice > div')).toHaveLength(2)
        await vi.advanceTimersByTimeAsync(501)
      }
      expect(view.findAll('.work-notice > div')).toHaveLength(kind === 'visibility' ? 0 : 1)
      if (kind === 'policy') {
        expect(core.restock.enabled).toBe(false)
        expect(reload).toHaveBeenCalledTimes(1)
      }
    } finally {
      view.unmount()
      vi.useRealTimers()
      vi.restoreAllMocks()
    }
  },
)
