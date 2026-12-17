import { create } from '@bufbuild/protobuf'
import { invoke } from '@tauri-apps/api/core'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import * as content from '../../core/content'
import { ContentReplySchema, ContentStatus, NameKind } from '../../proto/gen/mmk_pb'
import { defaults } from '../../settings/client'
import { useCoreStore } from '../../stores/core'
import { useSettingsStore } from '../../stores/settings'
import ContentView from '../ContentView.vue'
import Sharing from '../Sharing.vue'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())
beforeEach(() => {
  setActivePinia(createPinia())
  useSettingsStore().committed = {
    values: { desktop: defaults, automatic: true, field: false, locale: 'en' },
    blocked: null, invalid: [],
  }
})

async function switchToJapanese() {
  const settings = useSettingsStore()
  settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale: 'ja' } }
  await nextTick()
}

it('keeps schedule results while translating dates, status and accessible names', async () => {
  const facts = useCoreStore().combatFacts
  facts.acceptProcess(1n)
  facts.acceptSourceStarted(1n, 1n)
  const start = 1700000000n
  const query = vi.spyOn(content, 'queryContent').mockResolvedValue(create(ContentReplySchema, {
    status: ContentStatus.OK,
    body: { case: 'page', value: { items: [
      { body: { case: 'abyssSchedule', value: { startUnixSeconds: start, endUnixSeconds: start + 3600n } } },
    ] } },
  }))
  const view = mount(ContentView, { global: { stubs: { CombatShell: { template: '<slot />' } } } })
  await view.get('.tabs button').trigger('click')
  await flushPromises()
  const date = new Date(Number(start) * 1000)
  expect(view.get('article').text()).toContain(date.toLocaleString('en'))
  expect(view.get('[role=status]').text()).toContain('local data')
  expect(view.get('input').attributes('aria-label')).toBe('Code')
  await switchToJapanese()
  expect(view.get('article').text()).toContain(date.toLocaleString('ja'))
  expect(view.get('[role=status]').text()).toContain('ローカル')
  expect(view.get('input').attributes('aria-label')).toBe('番号')
  expect(query).toHaveBeenCalledOnce()
  query.mockResolvedValueOnce(create(ContentReplySchema, { status: ContentStatus.NOT_READY }))
  await view.get('.tabs button').trigger('click')
  await flushPromises()
  expect(view.get('[role=status]').text()).toContain('データの準備中')
  expect(view.text()).not.toContain('NOT_READY')
  query.mockResolvedValueOnce(create(ContentReplySchema, {
    status: ContentStatus.OK,
    body: { case: 'names', value: { items: [{ text: 'Original', status: ContentStatus.UNTRANSLATED }] } },
  })).mockRejectedValueOnce(new Error('missing icon'))
  await view.get('select').setValue(NameKind.COMBAT_JOB)
  await view.get('input').setValue('1')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.get('[role=status]').text()).toContain('Original · 未翻訳')
})

it('translates sharing controls and existing failures without showing native error details', async () => {
  vi.mocked(invoke).mockImplementation(async cmd => {
    if (cmd === 'remote_configure') throw 'invalidCertificate'
    return null
  })
  const view = mount(Sharing)
  await view.get('button').trigger('click')
  await flushPromises()
  expect(view.get('[role=alert]').text()).toContain('certificate')
  expect(view.find('[aria-label="Private key PEM path"]').exists()).toBe(true)
  await switchToJapanese()
  expect(view.get('[role=alert]').text()).toContain('証明書')
  expect(view.find('[aria-label="秘密鍵の PEM パス"]').exists()).toBe(true)
})
