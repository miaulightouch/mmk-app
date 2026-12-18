import { create } from '@bufbuild/protobuf'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import * as content from '../../core/content'
import { ContentReplySchema, ContentStatus, NameKind, PageKind, RecipeItemKind, Region } from '../../proto/gen/mmk_pb'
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
      { body: { case: 'shopProduct', value: { key, tabKey: '23', currencyKey: '8', basePrice: 45, restockCycle: 'Weekly', restockUtcOffsetMinutes: 480 } } },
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
  expect(view.get('article').text()).toContain('週一 06:00 UTC+8')
  expect(view.get('article').text()).not.toMatch(/\d{4}-\d{2}-\d{2}/)
  useCoreStore().character.sourceMs = 1797804000000n
  await flushPromises()
  expect(view.get('article').text()).toContain('2026-12-28 06:00 UTC+8')
  expect(view.text()).toContain('來源時間')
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

const ingredient = { kind: RecipeItemKind.ITEM, key: '7', quantity: 2 }
const processing = create(ContentReplySchema, {
  status: ContentStatus.OK, revision: 5n,
  body: { case: 'page', value: { items: [
    { body: { case: 'processingRecipe', value: {
      key: '101', materials: [ingredient], product: { ...ingredient, key: '8', quantity: 1 },
    } } },
  ] } },
})

it('batches typed recipe keys and keeps quantities, extra rewards and localised reasons', async () => {
  const query = vi.spyOn(content, 'queryContent')
    .mockResolvedValueOnce(create(ContentReplySchema, {
      status: ContentStatus.OK, revision: 5n,
      body: { case: 'page', value: { items: [
        { body: { case: 'craftingRecipe', value: {
          key: '99', materials: [ingredient, { kind: RecipeItemKind.QUEST_ITEM, key: '7', quantity: 3 }],
          products: [{ kind: RecipeItemKind.EQUIPMENT, key: '7' }, { kind: RecipeItemKind.TOOL, key: '7' }, ingredient],
          additionalReward: { ...ingredient, key: '8' },
        } } },
      ] } },
    }))
    .mockResolvedValueOnce(create(ContentReplySchema, {
      status: ContentStatus.OK, revision: 5n,
      body: { case: 'names', value: { items: [
        { status: ContentStatus.OK, text: '木材' }, { status: ContentStatus.OK, text: '木劍' },
        { status: ContentStatus.MISSING },
      ] } },
    }))
  const view = render()
  await view.findAll('.tabs button').find(b => b.text() === '製作')!.trigger('click')
  await flushPromises()
  const recipe = () => view.get('article').text()
  expect(recipe()).toMatch(/木材 #7 × 2.*任務道具.*#7.*未支援.*× 3.*木劍 #7 × —.*工具.*#7.*未支援.*木材 #7 × 2.*額外獎勵.*#8.*查無名稱.*× 2/)
  expect(query.mock.calls[1]![0]).toMatchObject({ sourceGeneration: 1n, body: { case: 'names', value: { keys: [
    { kind: NameKind.ITEM, key: '7' }, { kind: NameKind.EQUIPMENT, key: '7' }, { kind: NameKind.ITEM, key: '8' },
  ] } } })
  const settings = useSettingsStore()
  for (const [locale, missing] of [['ja', '名前が見つかりません'], ['en', 'Name not found']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await flushPromises()
    expect(recipe()).toContain(missing)
    expect(recipe()).toContain('木材')
  }
  expect(query).toHaveBeenCalledTimes(2)
})

it('discards delayed names across sources and reports unreadable and untranslated processing items', async () => {
  let finish!: (reply: typeof processing) => void
  const query = vi.spyOn(content, 'queryContent')
    .mockResolvedValueOnce(processing)
    .mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
    .mockResolvedValueOnce(processing)
    .mockResolvedValueOnce(create(ContentReplySchema, {
      status: ContentStatus.OK, revision: 5n,
      body: { case: 'names', value: { items: [
        { status: ContentStatus.UNREADABLE }, { status: ContentStatus.UNTRANSLATED, text: '原文' },
      ] } },
    }))
  const view = render()
  const button = view.findAll('.tabs button').find(b => b.text() === '加工')!
  await button.trigger('click')
  await flushPromises()
  const core = useCoreStore()
  core.combatFacts.acceptSourceStarted(1n, 2n)
  core.region = 'JP'
  await flushPromises()
  expect(view.find('article').exists()).toBe(false)
  await button.trigger('click')
  await flushPromises()
  expect(query.mock.calls[3]?.[0]).toMatchObject({ sourceGeneration: 2n, region: Region.JP })
  finish(create(ContentReplySchema, {
    status: ContentStatus.OK, revision: 5n,
    body: { case: 'names', value: { items: [{ status: ContentStatus.OK, text: '舊資料' }] } },
  }))
  await flushPromises()
  expect(view.get('article').text()).toMatch(/#7.*無法讀取.*× 2.*原文 #8.*缺少譯文.*× 1/)
  expect(view.text()).not.toContain('舊資料')
})

it('preserves processing codes on lookup failure and avoids mixing catalog revisions', async () => {
  vi.spyOn(content, 'queryContent').mockResolvedValueOnce(processing)
    .mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(processing)
    .mockResolvedValueOnce(create(ContentReplySchema, {
      status: ContentStatus.OK, revision: 6n,
      body: { case: 'names', value: { items: [{ status: ContentStatus.OK, text: '新版' }] } },
    }))
  const view = render()
  await view.findAll('.tabs button').find(b => b.text() === '加工')!.trigger('click')
  await flushPromises()
  expect(view.get('article').text()).toMatch(/#7.*資料無法取得.*× 2.*#8.*資料無法取得.*× 1/)
  await vi.advanceTimersByTimeAsync(30000)
  expect(view.get('article').text()).toContain('來源已變更')
  expect(view.text()).not.toContain('新版')
})

it('shows searchable job definitions even without a personal snapshot', async () => {
  const query = vi.spyOn(content, 'queryContent').mockResolvedValue(create(ContentReplySchema, {
    status: ContentStatus.OK, body: { case: 'page', value: { items: [
      { body: { case: 'partTimeJob', value: { key: 'Test_A', category: 'Basic', difficulty: 'Normal', objective: '採集' } } },
    ] } },
  }))
  const view = render()
  await view.findAll('button').find(b => b.text() === '兼職看板')!.trigger('click')
  await flushPromises()
  expect(query.mock.calls[0]![0].body.value).toMatchObject({ kind: PageKind.PART_TIME_JOB, limit: 2048 })
  expect(view.get('tbody').text()).toMatch(/採集.*基本.*普通.*Test_A/)
  await view.get('input[type=search]').setValue('特殊')
  expect(view.text()).not.toContain('Test_A')
})

it('distinguishes a JP replay date, no cycle and unknown in each locale and clears them on a switch', async () => {
  const core = useCoreStore()
  core.mode = 'recording'
  useSettingsStore().recordingLocale = 'zh-TW'
  core.region = 'JP'
  const items = [
    { key: '1', restockCycle: 'Weekly', restockUtcOffsetMinutes: 540 },
    { key: '2', restockCycle: 'None', restockUtcOffsetMinutes: 0 },
    { key: '3', restockCycle: 'Weekly', restockUtcOffsetMinutes: 480 },
    { key: '4', restockCycle: 'None' },
  ].map(value => ({ body: { case: 'shopProduct' as const, value } }))
  vi.spyOn(content, 'queryContent').mockResolvedValue(create(ContentReplySchema, {
    status: ContentStatus.OK, body: { case: 'page', value: { items } },
  }))
  const view = render()
  core.character.region = Region.JP
  core.character.sourceLive = false
  core.character.sourceMs = 1797800400000n
  core.combatFacts.endSource(1n, 1n)
  core.character.ended = true
  await view.findAll('button').find(b => b.text() === '商店')!.trigger('click')
  await flushPromises()
  const settings = useSettingsStore()
  for (const [locale, label, none, unknown] of [
    ['zh-TW', '回放時間', '無自動週期', '補貨時程未知'],
    ['ja', '再生時刻', '自動補充なし', '補充予定不明'],
    ['en', 'replay time', 'No automatic cycle', 'Unknown schedule'],
  ] as const) {
    settings.recordingLocale = locale
    await flushPromises()
    expect(view.text()).toContain(label)
    const rows = view.findAll('article').map(row => row.text())
    expect(rows[0]).toContain('2026-12-28 06:00 UTC+9')
    expect(rows[1]).toContain(none)
    expect(rows[2]).toContain(unknown)
    expect(rows[3]).toContain(unknown)
  }
  core.combatFacts.acceptSourceStarted(1n, 2n)
  core.character.reset()
  await flushPromises()
  expect(view.findAll('article')).toHaveLength(0)
})

it('follows a confirmed live source without inventory, then freezes a recording across EOF', async () => {
  vi.useRealTimers()
  vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] })
  vi.setSystemTime(1797803999000)
  const core = useCoreStore()
  const source = (generation: bigint, sourceLive?: boolean, ended = false) => core.receiveCharacter({
    process: 1n, source: generation, region: 'TW', active: true,
    character: { sourceMs: 1797803999000n, sourceLive, ended },
  })
  const query = vi.spyOn(content, 'queryContent').mockResolvedValue(shop('101'))
  source(1n, true)
  const view = render(false)
  const open = async () => {
    await view.findAll('button').find(b => b.text() === '商店')!.trigger('click')
    await flushPromises()
  }
  const date = () => view.get('article').text()
  await open()
  expect(core.character.inventory).toBeUndefined()
  expect(date()).toContain('2026-12-21 06:00 UTC+8')
  await vi.advanceTimersByTimeAsync(1000)
  expect(date()).toContain('2026-12-28 06:00 UTC+8')
  expect(view.text()).toContain('目前時鐘')
  vi.setSystemTime(1797803998000)
  await vi.advanceTimersByTimeAsync(1000)
  expect(date()).toContain('2026-12-21 06:00 UTC+8')
  expect(query).toHaveBeenCalledTimes(1)
  core.mode = 'live'
  source(2n, false)
  await flushPromises()
  await open()
  await vi.advanceTimersByTimeAsync(2000)
  expect(date()).toContain('2026-12-21 06:00 UTC+8')
  expect(view.text()).toContain('回放時間')
  source(2n, false, true)
  source(1n, true)
  await vi.advanceTimersByTimeAsync(2000)
  expect(date()).toContain('2026-12-21 06:00 UTC+8')
  source(3n)
  await flushPromises()
  await open()
  expect(view.text()).toContain('來源時間')
  expect(date()).toContain('2026-12-21 06:00 UTC+8')
  core.receiveCharacter(null)
  await flushPromises()
  expect(view.findAll('article')).toHaveLength(0)
})
