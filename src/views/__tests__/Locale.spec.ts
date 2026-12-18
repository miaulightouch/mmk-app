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
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})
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

it.each([
  ['zh-TW', /所有帳號.*戰鬥.*公會聊天歷史/, /瀏覽紀錄.*勿轉傳/, /錄檔.*繼續分享.*停止分享.*失效/, /金鑰.*內容.*截取.*可信任網路.*建議使用 HTTPS/],
  ['ja', /全アカウント.*戦闘.*ギルドチャット履歴/, /閲覧履歴.*転送しない/, /記録ファイル.*共有は続.*無効.*共有を停止/, /鍵.*内容.*傍受.*信頼できるネットワーク.*HTTPS を推奨/],
  ['en', /Anyone.*combat.*guild chat history.*all accounts/, /browser history.*do not forward/i, /recording.*sharing continues.*stop sharing.*revoke/i, /key.*content.*intercepted.*trusted networks.*recommend HTTPS/i],
] as const)('shows link risks and follows the active protocol over the draft in %s', async (locale, access, history, playback, interception) => {
  const settings = useSettingsStore()
  settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
  vi.useFakeTimers()
  let scheme: 'http' | 'https' | null = null
  vi.mocked(invoke).mockImplementation(async cmd => {
    if (cmd !== 'remote_info' || !scheme) return null
    return { url: scheme + '://example.invalid/?token=mock-only', qr: '<svg/>', admin: false, host: 'example.invalid' }
  })
  const view = mount(Sharing)
  function checkWarnings(http: boolean) {
    const text = view.findAll('p').filter(p => p.isVisible()).map(p => p.text()).join(' ')
    expect(text).toMatch(access)
    expect(text).toMatch(history)
    expect(text).toMatch(playback)
    expect(text).not.toMatch(/mock-only|example\.invalid/)
    if (http) expect(text).toMatch(interception)
    else expect(text).not.toMatch(/\bHTTP\b/)
  }

  await vi.advanceTimersByTimeAsync(0)
  checkWarnings(true)
  await view.get('details input').setValue('cert.pem')
  checkWarnings(false)
  await view.get('details input:last-child').setValue('key.pem')

  scheme = 'http'
  await vi.advanceTimersByTimeAsync(4000)
  checkWarnings(true)
  await view.findAll('button')[1]!.trigger('click')
  expect(view.get('input[readonly]').isVisible()).toBe(true)
  checkWarnings(true)

  scheme = null
  await vi.advanceTimersByTimeAsync(4000)
  checkWarnings(false)
  await view.get('details input').setValue('')
  checkWarnings(false)
  await view.get('details input:last-child').setValue('')
  checkWarnings(true)

  scheme = 'https'
  await vi.advanceTimersByTimeAsync(4000)
  checkWarnings(false)
  await view.findAll('button')[1]!.trigger('click')
  expect(view.get('input[readonly]').isVisible()).toBe(true)
  checkWarnings(false)
})
