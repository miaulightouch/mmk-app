import { serialize } from '../../remote'
import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { nextTick } from 'vue'
import { it, expect, beforeEach, vi, afterEach } from 'vitest'
import { defaults } from '../../settings/client'
import { useSettingsStore } from '../../stores/settings'
import { useCoreStore } from '../../stores/core'
import * as content from '../../core/content'
import {
  ContentReplySchema, ContentStatus, EntityAction, EntityKind, FactSchema,
  InventoryDetails_Location as Location, NameKind, PageKind, PersonalProgressSchema, RecipeItemKind, Region,
} from '../../proto/gen/mmk_pb'
import ProgressView from '../ProgressView.vue'

function stack(rowKey: bigint, quantity: bigint, location = Location.BAG, kind = NameKind.ITEM) {
  return { rowKey, location, kind, quantity, sheet: 4294967295 }
}

function identify(accountId = 'one', characterId = 'local', liveCapture = false) {
  const { character } = useCoreStore()
  character.apply(create(FactSchema, {
    region: Region.TW, accountId, body: { case: 'entity', value: {
      instanceId: 1n, characterId, kind: EntityKind.PLAYER, isLocal: true, action: EntityAction.UPSERT,
    } },
  }))
  character.apply(create(FactSchema, {
    region: Region.TW, accountId, body: { case: 'inventory', value: {
      instanceId: 1n, characterId, liveCapture, progress: {}, details: { rows: [
        stack(1n, 3n), stack(2n, 2n), stack(3n, 7n, Location.PERSONAL),
        stack(4n, 11n, Location.SHARED), stack(5n, 20n, Location.BAG, NameKind.EQUIPMENT),
      ] },
    } },
  }))
}

const product = (key: string, rewardName: string, basePrice: number, paymentItem = 4294967295) =>
  ({ body: { case: 'shopProduct' as const, value: {
    key, tabKey: '9', limitScope: 'Account', purchaseLimit: 5, rewardName, rewardParameter: 'Code' + key, rewardAmountInput: 17,
    basePrice, paymentItem, paymentName: '代幣', restockCycle: 'Daily', restockUtcOffsetMinutes: 480,
  } } })
const identity = { status: ContentStatus.OK, region: Region.TW, sourceGeneration: 1n, revision: 7n }
const page = create(ContentReplySchema, { ...identity, body: { case: 'page', value: {
  items: [product('4294967294', '蘋果', 4), product('2', '梨子', 3), product('3', '免費', 0), product('4', '未知', 2, 0)],
} } })
const missing = create(ContentReplySchema, { status: ContentStatus.UNREADABLE })

beforeEach(() => {
  setActivePinia(createPinia())
  useSettingsStore().committed = {
    values: { desktop: defaults, automatic: true, field: false, locale: 'zh-TW' },
    invalid: [], blocked: null,
  }
  const core = useCoreStore()
  core.combatFacts.acceptProcess(1n)
  core.combatFacts.acceptSourceStarted(1n, 1n)
  identify()
  vi.spyOn(content, 'queryContent').mockImplementation(async ({ body }) =>
    body.case === 'page' && body.value.kind === PageKind.SHOP_PRODUCT ? page : missing)
})
afterEach(() => vi.restoreAllMocks())

it('never lets a detached tracking button change a new plan after a brief loss of details', async () => {
  const core = useCoreStore()
  const view = await open()
  const oldAdd = view.get('[data-track]')
  await oldAdd.trigger('click')
  const oldRemove = view.get('[data-remove]')
  core.character.apply(create(FactSchema, {
    region: Region.TW, accountId: 'one', body: { case: 'inventory', value: {
      instanceId: 1n, characterId: 'local', progress: {},
    } },
  }))
  identify()
  await flushPromises()
  expect(core.trackedProducts.size).toBe(0)
  await oldAdd.trigger('click')
  expect(core.trackedProducts.size).toBe(0)
  await view.get('[data-track]').trigger('click')
  await oldRemove.trigger('click')
  expect(core.trackedProducts.size).toBe(1)
  view.unmount()
})

it('shows the session-only restock choice in three languages, disabled without native evidence', async () => {
  identify('one', 'local', true)
  const view = await open()
  await view.get('[data-track]').trigger('click')
  const settings = useSettingsStore()
  for (const [locale, label] of [['zh-TW','補貨提醒'],['ja','入荷通知'],['en','Restock reminders']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    expect(view.text()).toContain(label)
    expect(view.get<HTMLInputElement>('[data-restock]').element.disabled).toBe(true)
  }
  view.unmount()
})

async function open() {
  const view = mount(ProgressView, { props: { progress: create(PersonalProgressSchema) } })
  await view.get('[data-tracking]').trigger('click')
  await flushPromises()
  return view
}

it('tracks unpurchased products, shares bag stacks once and updates from personal deltas', async () => {
  const view = await open()
  expect(view.findAll('[data-track]')).toHaveLength(2)
  const search = view.get('input[type=search]')
  for (const term of ['蘋果', 'code4294967294', '-2']) {
    await search.setValue(term)
    expect(view.findAll('[data-track]')).toHaveLength(1)
    expect(view.get('[data-products]').text()).toContain('蘋果')
  }
  await view.get('[data-track]').trigger('click')
  await search.setValue('梨')
  await view.get('[data-track]').trigger('click')
  const totals = () => view.findAll('[data-totals] td').map(x => x.text())
  expect(totals()[0]).toContain('代幣')
  expect(totals().slice(1)).toEqual(['7', '5', '7', '11', '2'])
  const count = view.get<HTMLInputElement>('[data-count]')
  for (const bad of ['0', '-3', '1.7', '', '1e9', '9'.repeat(21)]) {
    await count.setValue(bad)
    expect(count.element.value).toBe('1')
    expect(totals()[1]).toBe('7')
  }
  await count.setValue('9007199254740993')
  expect(totals()[1]).toBe('36028797018963975')
  await count.setValue('2')
  expect(totals()[5]).toBe('6')
  count.element.value = '12'
  await count.trigger('input')
  useCoreStore().character.apply(create(FactSchema, {
    region: Region.TW, accountId: 'one', body: { case: 'inventory', value: {
      instanceId: 1n, characterId: 'local', sourceMs: 10n,
      itemUpdate: { change: { case: 'row', value: stack(1n, 9007199254740993n) } },
    } },
  }))
  await nextTick()
  expect(count.element.value).toBe('12')
  await count.trigger('change')
  expect(totals().slice(1)).toEqual(['51', '9007199254740995', '7', '11', '0'])
  const settings = useSettingsStore()
  for (const [locale, label] of [['zh-TW', '背包缺額'], ['ja', 'バッグ不足数'], ['en', 'Bag shortage']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    expect(view.text()).toContain(label)
    expect(totals()[1]).toBe('51')
  }
  await view.get('[data-remove]').trigger('click')
  expect(totals()[1]).toBe('3')
  view.unmount()
})

it('preserves plans across navigation only for the same source and player', async () => {
  const core = useCoreStore()
  let view = await open()
  for (const change of [
    () => identify('one', 'other'), () => identify('two', 'other'),
    () => { core.character.invalidate(); identify('two', 'other') },
    () => { core.combatFacts.acceptSourceStarted(1n, 2n) },
  ]) {
    await view.get('[data-track]').trigger('click')
    view.unmount()
    view = await open()
    expect(view.findAll('[data-remove]')).toHaveLength(1)
    change()
    await flushPromises()
    expect(view.find('[data-remove]').exists()).toBe(false)
  }
  await view.get('[data-track]').trigger('click')
  core.character.invalidate()
  await nextTick()
  expect(core.trackedProducts.size).toBe(0)
  expect(view.text()).toContain('完整物品快照')
  expect(view.find('[data-track]').exists()).toBe(false)
  expect(view.find('[data-totals]').exists()).toBe(false)
  view.unmount()
})

it('commits a draft after an item update and keeps it through snapshot and navigation', async () => {
  const view = await open()
  await view.get('input[type=search]').setValue('梨')
  await view.get('[data-track]').trigger('click')
  const count = view.get<HTMLInputElement>('[data-count]')
  await count.setValue('7')
  count.element.value = '9'
  await count.trigger('input')
  useCoreStore().character.apply(create(FactSchema, {
    region: Region.TW, accountId: 'one', body: { case: 'inventory', value: {
      instanceId: 1n, characterId: 'local', itemUpdate: { change: { case: 'row', value: stack(1n, 4n) } },
    } },
  }))
  await nextTick()
  expect(view.get('[data-count]').element).toBe(count.element)
  expect(count.element.value).toBe('9')
  await count.trigger('change')
  identify()
  await nextTick()
  view.unmount()
  const reopened = await open()
  expect(reopened.get<HTMLInputElement>('[data-count]').element.value).toBe('9')
  expect(reopened.findAll('[data-totals] td')[1]!.text()).toBe('27')
  reopened.unmount()
})

it.each(['account', 'round trip', 'source'])('ignores a delayed count change after switching (%s)', async change => {
  const core = useCoreStore()
  const view = await open()
  await view.get('input[type=search]').setValue('梨')
  await view.get('[data-track]').trigger('click')
  const count = view.get<HTMLInputElement>('[data-count]')
  await count.setValue('7')
  count.element.value = '9'
  await count.trigger('input')
  identify()
  await nextTick()
  expect(view.get<HTMLInputElement>('[data-count]').element.value).toBe('9')
  expect(core.trackedProducts.get('2')).toBe(7n)
  if (change === 'source') core.combatFacts.acceptSourceStarted(1n, 2n)
  else {
    identify('two')
    if (change === 'round trip') identify()
  }
  await flushPromises()
  // A focused WebView input can fire change during removal, after the plan has been cleared.
  await count.trigger('change')
  expect(view.find('[data-count]').exists()).toBe(false)
  expect(view.find('[data-totals]').exists()).toBe(false)
  expect(view.get<HTMLInputElement>('input[type=search]').element.value).toBe('')
  await view.get('input[type=search]').setValue('梨')
  await view.get('[data-track]').trigger('click')
  await count.trigger('change')
  expect(view.get<HTMLInputElement>('[data-count]').element.value).toBe('1')
  view.unmount()
})

it('ignores a late catalog after changing account and allows retry after failure', async () => {
  let resolve!: (reply: typeof page) => void
  vi.mocked(content.queryContent).mockResolvedValueOnce(missing)
    .mockReturnValueOnce(new Promise(done => { resolve = done }))
    .mockRejectedValueOnce(new Error('unavailable'))
  const view = await open()
  identify('two')
  await flushPromises()
  resolve(page)
  await flushPromises()
  expect(view.find('[data-track]').exists()).toBe(false)
  await view.get('[data-retry]').trigger('click')
  await flushPromises()
  expect(view.findAll('[data-track]')).toHaveLength(2)
  view.unmount()
})
const ordinary = (key: string, quantity: number) => ({ key, quantity, kind: RecipeItemKind.ITEM })
const craft = (key: string, output = '4294967295', input = '20') => ({
  body: { case: 'craftingRecipe' as const, value: { key, products: [ordinary(output, 2)], materials: [ordinary(input, 3)] } },
})
function craftPage(nextCursor = '', key = '1', output = '4294967295') {
  return create(ContentReplySchema, { ...identity, body: { case: 'page', value: {
    nextCursor, items: [craft(key, output)],
  } } })
}
const processing = create(ContentReplySchema, { ...identity, body: { case: 'page', value: {
  items: [{ body: { case: 'processingRecipe', value: {
    key: '1', product: ordinary('20', 1), materials: [ordinary('30', 5)],
  } } }],
} } })
function recipes(read: (cursor: string) => Promise<typeof page>) {
  vi.mocked(content.queryContent).mockImplementation(async ({ body }) => {
    if (body.case === 'names') return create(ContentReplySchema, { ...identity, body: { case: 'names', value: {
      items: body.value.keys.map(k => ({ status: ContentStatus.OK, text: '材料' + k.key })),
    } } })
    if (body.case !== 'page') return missing
    if (body.value.kind === PageKind.SHOP_PRODUCT) return page
    if (body.value.kind === PageKind.PROCESSING_RECIPE) return processing
    return body.value.kind === PageKind.CRAFTING_RECIPE ? read(body.value.cursor) : missing
  })
}

async function trackPair() {
  const view = await open()
  await view.get('[data-track]').trigger('click')
  await view.get('[data-track]').trigger('click')
  await flushPromises()
  return view
}

it('combines both complete pages with processing, resolving names once across count, locale and bag changes', async () => {
  const reads: string[] = []
  recipes(async cursor => {
    reads.push(cursor)
    return cursor ? craftPage('', '2') : craftPage('next', '1', '99')
  })
  const view = await trackPair()
  expect(view.get('[data-materials]').text()).toContain('材料30')
  expect(view.get('[data-materials] tbody tr').attributes('data-shortage')).toBe('15')
  expect(view.findAll('[data-steps] tbody tr').map(row => row.attributes('data-batches'))).toEqual(['1', '3'])
  await view.get('[data-count]').setValue('2')
  expect(view.get('[data-materials] tbody tr').attributes('data-shortage')).toBe('45')
  const settings = useSettingsStore()
  for (const [locale, label] of [['zh-TW', '底層缺料'], ['ja', '不足する基礎素材'], ['en', 'Base material shortages']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    expect(view.get('[data-recipes]').text()).toContain(label)
  }
  for (const [id, amount, location, kind] of [
    [8n, 1n, Location.BAG, NameKind.ITEM], [9n, 3n, Location.BAG, NameKind.ITEM],
    [10n, 8n, Location.PERSONAL, NameKind.ITEM], [11n, 8n, Location.SHARED, NameKind.ITEM],
    [12n, 8n, Location.BAG, NameKind.EQUIPMENT],
  ] as const) {
    useCoreStore().character.apply(create(FactSchema, {
      region: Region.TW, accountId: 'one', body: { case: 'inventory', value: {
        instanceId: 1n, characterId: 'local', sourceMs: id,
        itemUpdate: { change: { case: 'row', value: { ...stack(id, amount, location, kind), sheet: 30 } } },
      } },
    }))
  }
  await flushPromises()
  expect(view.get('[data-materials] tbody tr').attributes('data-shortage')).toBe('41')
  expect(reads).toEqual(['', 'next'])
  useCoreStore().character.invalidate()
  await nextTick()
  expect(view.find('[data-recipes]').exists()).toBe(false)
  view.unmount()
})

it.each(['duplicate', 'repeated cursor', 'unreadable', 'empty', 'mixed revision', 'shop mismatch', 'unknown output', 'wrong type'])(
  'retains payments and retries after %s without publishing partial results', async problem => {
    recipes(async cursor => {
      if (problem === 'shop mismatch') return { ...craftPage(), revision: 8n }
      if (!cursor) return craftPage('next')
      switch (problem) {
        case 'duplicate': return craftPage()
        case 'repeated cursor': return craftPage('next', '2')
        case 'empty': return create(ContentReplySchema, { ...identity, body: { case: 'page', value: {} } })
        case 'mixed revision': return { ...craftPage('', '2'), revision: 8n }
        case 'unknown output': return create(ContentReplySchema, { ...identity, body: { case: 'page', value: {
          items: [{ body: { case: 'craftingRecipe', value: { key: '2', products: [], materials: [ordinary('1', 1)] } } }],
        } } })
        case 'wrong type': return processing
        default: return missing
      }
    })
    const view = await trackPair()
    expect(view.get('[data-totals]').text()).toContain('代幣')
    expect(view.find('[data-recipes]').exists()).toBe(false)
    recipes(async cursor => cursor ? craftPage('', '2') : craftPage('next'))
    await view.get('[data-retry-recipes]').trigger('click')
    await flushPromises()
    expect(view.get('[data-unresolved] tbody tr').attributes('data-reason')).toBe('multiple')
    expect(view.get('[data-unresolved] tbody tr').attributes('data-shortage')).toBe('2')
    expect(view.find('[data-materials] tbody tr').exists()).toBe(false)
    view.unmount()
  })

it('keeps the known payment name for a leaf and clears results when tracking ends', async () => {
  recipes(async () => craftPage('', '2', '99'))
  const view = await trackPair()
  expect(view.get('[data-materials]').text()).toContain('代幣')
  expect(view.get('[data-materials] tbody tr').attributes('data-shortage')).toBe('2')
  await view.get('[data-remove]').trigger('click')
  await view.get('[data-remove]').trigger('click')
  expect(view.find('[data-recipes]').exists()).toBe(false)
  view.unmount()
})

it('explains cycle and unavailable states across locales and clears on source change', async () => {
  const circular = create(ContentReplySchema, { ...identity, body: { case: 'page', value: {
    items: [craft('1', '4294967295', '4294967295')],
  } } })
  recipes(async () => circular)
  const view = await trackPair()
  const settings = useSettingsStore()
  for (const [locale, reason] of [['zh-TW', '循環配方'], ['ja', 'レシピが循環'], ['en', 'Recipe cycle']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    expect(view.get('[data-unresolved]').text()).toContain(reason)
    expect(view.get('[data-unresolved] tbody tr').attributes('data-shortage')).toBe('2')
  }
  useCoreStore().combatFacts.acceptSourceStarted(1n, 2n)
  await flushPromises()
  expect(view.find('[data-recipes]').exists()).toBe(false)
  view.unmount()
})

it('rejects a late response after an account change', async () => {
  let resolve!: (reply: typeof page) => void
  recipes(() => new Promise(done => { resolve = done }))
  const view = await trackPair()
  expect(view.text()).toContain('讀取同版配方')
  expect(view.get('[data-totals]').text()).toContain('代幣')
  recipes(async () => missing)
  identify('two')
  await flushPromises()
  await view.get('[data-track]').trigger('click')
  resolve(craftPage())
  await flushPromises()
  expect(view.find('[data-recipes]').exists()).toBe(false)
  expect(view.find('[data-retry-recipes]').exists()).toBe(true)
  view.unmount()
})

it('retires a focused count and both searches on a failed share in all locales', async () => {
  const core = useCoreStore()
  const settings = useSettingsStore()
  const { default: CharacterView } = await import('../CharacterView.vue')
  const view = mount(CharacterView, { global: { stubs: { RouterLink: true } } })
  await view.get('[data-tracking]').trigger('click')
  await flushPromises()
  await view.get('input[type=search]').setValue('梨')
  await view.get('[data-track]').trigger('click')
  const count = view.get<HTMLInputElement>('[data-count]')
  await count.setValue('7')
  count.element.value = '9'
  await count.trigger('input')
  core.receiveCharacter({ process: 1n, source: 1n, active: false, failed: true, character: null })
  await count.trigger('change')
  await count.trigger('blur')
  await flushPromises()
  expect(core.trackedProducts.size).toBe(0)
  expect(view.find('input').exists()).toBe(false)
  expect(view.find('[data-track]').exists()).toBe(false)
  for (const [locale, label] of [['zh-TW', '來源故障'], ['ja', 'ソースエラー'], ['en', 'Source failed']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    expect(view.get('[role=alert]').text()).toBe(label)
    expect(view.text()).not.toMatch(/觀察中|記録中|Observing/)
  }
  view.unmount()
})

it('advances candidates and tracked products together at replay EOF without refetching', async () => {
  const { character } = useCoreStore()
  character.sourceMs = 1797803999999n
  const view = await open()
  expect(view.get('[data-products]').text()).toContain('2026-12-21 06:00 UTC+8')
  await view.get('[data-track]').trigger('click')
  await flushPromises()
  const requests = vi.mocked(content.queryContent).mock.calls.length
  character.sourceMs += 1n
  character.ended = true
  await nextTick()
  expect(view.get('[data-products]').text()).toContain('2026-12-22 06:00 UTC+8')
  expect(view.get('[data-remove]').element.parentElement?.textContent).toContain('2026-12-22 06:00 UTC+8')
  expect(content.queryContent).toHaveBeenCalledTimes(requests)
  view.unmount()
})

it('uses the current live clock across a boundary and rollback without refreshing products', async () => {
  vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] })
  vi.setSystemTime(1797803999000)
  identify('one', 'local', true)
  const view = await open()
  try {
    expect(view.text()).toContain('目前時鐘')
    expect(view.get('[data-products]').text()).toContain('2026-12-21 06:00 UTC+8')
    const requests = vi.mocked(content.queryContent).mock.calls.length
    await vi.advanceTimersByTimeAsync(1000)
    expect(view.get('[data-products]').text()).toContain('2026-12-22 06:00 UTC+8')
    vi.setSystemTime(1797803998000)
    await vi.advanceTimersByTimeAsync(1000)
    expect(view.get('[data-products]').text()).toContain('2026-12-21 06:00 UTC+8')
    expect(content.queryContent).toHaveBeenCalledTimes(requests)
    useCoreStore().character.invalidate()
    await nextTick()
    expect(view.text()).not.toContain('06:00 UTC+8')
  } finally {
    view.unmount()
    vi.useRealTimers()
  }
})

it('prefers an explicit recording marker over a conflicting inventory flag', async () => {
  const core = useCoreStore()
  core.receiveCharacter({ process: 1n, source: 2n, region: 'TW', active: true,
    character: { sourceLive: false, sourceMs: 1797803999000n } })
  identify('one', 'local', true)
  const view = await open()
  expect(view.text()).toContain('回放時間')
  expect(view.get('[data-products]').text()).toContain('2026-12-21 06:00 UTC+8')
  view.unmount()
})

it('keeps estimates, history and missing evidence consistent in all personal shop views', async () => {
  const { character } = useCoreStore()
  const t = 1797804000000n
  const owner = { instanceId: 1n, characterId: 'local', sourceMs: t }
  const progress = { purchasesComplete: true, manualTabsComplete: true,
    shops: [{ key: -2n, count: 3n, timeRaw: t }] }
  character.apply(create(FactSchema, {
    region: Region.TW, accountId: 'one', tsNs: t * 1000000n,
    body: { case: 'inventory', value: { ...owner, details: {}, progress } },
  }))
  const view = mount(ProgressView, { props: { progress: character.inventory!.progress! } })
  await view.findAll('button').find(b => b.text().includes('商店'))!.trigger('click')
  await flushPromises()
  expect(view.get('tbody').text()).toContain('估剩 2')
  await view.get('[data-tracking]').trigger('click')
  await flushPromises()
  await view.get('[data-track]').trigger('click')
  const settings = useSettingsStore()
  for (const [locale, remaining, missing, history] of [
    ['zh-TW', '估剩 2', '無購買紀錄', '歷史 3'],
    ['ja', '推定残り 2', '購入記録なし', '購入履歴 3'],
    ['en', 'Est. left 2', 'No purchase record', 'Recorded 3'],
  ] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    expect(view.get('[data-products]').text()).toContain(missing)
    for (const block of [view.get('[data-products]').text(), view.get('[data-remove]').element.parentElement?.textContent]) {
      expect(block).toContain(remaining)
      expect(block).toContain(history)
    }
  }
  character.sourceMs = t + 86400000n
  character.ended = true
  await nextTick()
  expect(view.get('[data-products]').text()).toContain('Est. left 5')
  character.invalidate()
  await nextTick()
  expect(view.text()).not.toContain('Est. left')
  view.unmount()
})

it('retires shared and displayed purchase estimates on zone change until a scoped baseline arrives', async () => {
  const core = useCoreStore()
  const actor = core.character
  actor.reset()
  const t = 1797804000000n
  const owner = { instanceId: 1n, characterId: 'local' }
  const progress = { purchasesComplete: true, manualTabsComplete: true,
    shops: [{ key: -2n, count: 3n, timeRaw: t }] }
  const identify = (personalZone: bigint) => actor.apply(create(FactSchema, {
    region: Region.TW, personalZone, body: { case: 'entity', value: {
      ...owner, kind: EntityKind.PLAYER, isLocal: true, action: EntityAction.UPSERT,
    } },
  }))
  const inventory = (personalZone: bigint, shopUpdate = false) => actor.apply(create(FactSchema, {
    region: Region.TW, personalZone, tsNs: t * 1000000n, body: { case: 'inventory',
      value: { ...owner, sourceMs: t, shopUpdate, details: shopUpdate ? undefined : {},
        progress: shopUpdate ? { purchasesComplete: true, shops: progress.shops } : progress } },
  }))
  const zone = (zoneGeneration: bigint) => actor.apply(create(FactSchema, {
    region: Region.TW, body: { case: 'zone', value: { zoneGeneration, zoneId: 1n } },
  }))
  zone(1n)
  identify(1n)
  inventory(1n)
  const view = await open()
  await view.get('[data-track]').trigger('click')
  expect(view.text()).toContain('估剩 2')
  zone(2n)
  inventory(1n, true)
  await nextTick()
  expect(view.text()).not.toContain('估剩 2')
  expect(view.text()).toContain('歷史 3')
  expect(serialize(core.sharedCharacter())).toContain('"purchasesComplete":false')
  identify(2n)
  inventory(2n, true)
  await nextTick()
  expect(view.text()).not.toContain('估剩 2')
  inventory(2n)
  await nextTick()
  expect(view.text()).toContain('估剩 2')
  view.unmount()
})
