import { create } from '@bufbuild/protobuf'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import * as content from '../../core/content'
import { ContentReplySchema, ContentStatus, PageKind } from '../../proto/gen/mmk_pb'
import { defaults } from '../../settings/client'
import { useCoreStore } from '../../stores/core'
import { useSettingsStore } from '../../stores/settings'
import ContentView from '../ContentView.vue'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
enableAutoUnmount(afterEach)
afterEach(() => {
  vi.restoreAllMocks()
  vi.useRealTimers()
})
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  setActivePinia(createPinia())
  useSettingsStore().committed = {
    values: { desktop: defaults, automatic: true, field: false, locale: 'zh-TW' },
    blocked: null, invalid: [],
  }
})

function render(active = true) {
  if (active) {
    const facts = useCoreStore().combatFacts
    facts.acceptProcess(1n)
    facts.acceptSourceStarted(1n, 1n)
  }
  return mount(ContentView, { global: { stubs: { CombatShell: { template: '<slot />' } } } })
}

function shop(key: string, nextCursor = '') {
  return create(ContentReplySchema, {
    status: ContentStatus.OK,
    body: { case: 'page', value: { nextCursor, items: [
      { body: { case: 'shopProduct', value: { key, tabKey: '23', currencyKey: '8', basePrice: 45 } } },
    ] } },
  })
}

it('explains where to start a source before any lookup', () => {
  const query = vi.spyOn(content, 'queryContent')
  const view = render(false)
  expect(view.get('[role=status]').text()).toMatch(/即時戰鬥.*錄檔.*播放/)
  expect(query).not.toHaveBeenCalled()
})

it('opens the shop, advances with its cursor and refreshes only the active page', async () => {
  const query = vi.spyOn(content, 'queryContent')
    .mockResolvedValueOnce(shop('101', 'opaque'))
    .mockResolvedValueOnce(shop('102'))
    .mockResolvedValueOnce(shop('103'))
  const view = render()
  const button = (name: string) => view.findAll('button').find(b => b.text() === name)!
  await button('商店').trigger('click')
  await flushPromises()
  expect(view.get('article').text()).toMatch(/#101.*分頁 #23.*基準價 45.*貨幣 #8/)
  expect(button('商店').attributes('aria-pressed')).toBe('true')
  await button('下一頁').trigger('click')
  await flushPromises()
  expect(view.get('article').text()).toContain('#102')
  expect(button('下一頁')).toBeUndefined()
  await vi.advanceTimersByTimeAsync(30000)
  expect(view.get('article').text()).toContain('#103')
  expect(query.mock.calls.map(([q]) => q.body.value)).toMatchObject(
    ['', 'opaque', 'opaque'].map(cursor => ({ kind: PageKind.SHOP_PRODUCT, cursor, limit: 25 })),
  )
  await view.get('input').setValue('1')
  await vi.advanceTimersByTimeAsync(60000)
  expect(query).toHaveBeenCalledTimes(3)
})

it('refreshes empty schedules without overwriting a later tab choice', async () => {
  const empty = create(ContentReplySchema, { status: ContentStatus.OK, body: { case: 'page', value: {} } })
  let finish!: (reply: typeof empty) => void
  const query = vi.spyOn(content, 'queryContent')
    .mockResolvedValueOnce(empty)
    .mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
    .mockResolvedValueOnce(shop('104'))
  const view = render()
  await view.get('.tabs button').trigger('click')
  await flushPromises()
  await vi.advanceTimersByTimeAsync(30000)
  expect(query).toHaveBeenCalledTimes(2)
  await view.findAll('button').find(b => b.text() === '商店')!.trigger('click')
  finish(empty)
  await flushPromises()
  expect(view.get('article').text()).toContain('#104')
  view.unmount()
  await vi.advanceTimersByTimeAsync(30000)
  expect(query).toHaveBeenCalledTimes(3)
})
