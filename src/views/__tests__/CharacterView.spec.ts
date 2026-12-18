import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { nextTick } from 'vue'
import { RouterView } from 'vue-router'
import { afterEach, expect, it, vi } from 'vitest'
import router from '../../router'
import * as content from '../../core/content'
import {
  ContentReplySchema, ContentStatus, EntityAction, EntityKind, FactSchema,
  InventoryDetails_Location as Location, NameKind, Region,
} from '../../proto/gen/mmk_pb'
import { defaults } from '../../settings/client'
import { useSettingsStore } from '../../stores/settings'
import { useCoreStore } from '../../stores/core'

afterEach(() => vi.restoreAllMocks())

it.each([
  ['zh-TW', '未知', '未組隊', '已結束'],
  ['ja-JP', '不明', '未加入', '終了'],
  ['en-US', 'Unknown', 'No party', 'Ended'],
])('keeps observations across navigation in %s without leaking keys', async (locale, unknown, solo, ended) => {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue(locale)
  const pinia = createPinia()
  await router.push('/')
  const view = mount(RouterView, { global: { plugins: [pinia, router] } })
  expect(view.find('a[href="/diagnostics"]').exists()).toBe(true)
  expect(view.find('a[href="/character"]').exists()).toBe(true)
  await view.get('a[href="/character"]').trigger('click')
  await flushPromises()
  await vi.waitFor(() => expect(view.find('h1').exists()).toBe(true))
  expect(view.find('dl').exists()).toBe(false)
  const { character } = useCoreStore(pinia)
  const source = { region: Region.JP, sourceGeneration: 1n }
  const keys = { instanceId: 891234567n, characterId: 'private-key' }
  const zone = { zoneGeneration: 2n }
  character.apply(create(FactSchema, {
    ...source,
    body: { case: 'zone', value: { ...zone, zoneId: 923456789n } },
  }))
  character.apply(create(FactSchema, {
    ...source,
    body: { case: 'entity', value: { ...keys, action: EntityAction.UPSERT, kind: EntityKind.PLAYER, isLocal: true } },
  }))
  await nextTick()
  expect(view.findAll('dd').map((dd) => dd.text())).toEqual([unknown, unknown, unknown, unknown])
  expect(view.find('footer').exists()).toBe(true)
  await router.push('/')
  character.apply(create(FactSchema, {
    ...source,
    body: { case: 'characterPosition', value: { ...zone, instanceId: keys.instanceId, x: 0, y: -2.5 } },
  }))
  character.apply(create(FactSchema, {
    ...source,
    body: { case: 'partyRoster', value: {
      ...zone, localCharacterId: keys.characterId, change: { case: 'snapshot', value: {} },
    } },
  }))
  for (const kind of [1, 2] as const) character.apply(create(FactSchema, {
    ...source,
    body: { case: 'mapSighting', value: { ...zone, kind, sheetId: 12, x: kind, y: 3 } },
  }))
  character.ended = true
  await router.push('/character')
  await nextTick()
  expect(view.findAll('.map-dot')).toHaveLength(2)
  await view.get('.party-map button:nth-of-type(2)').trigger('click')
  expect(view.findAll('.map-dot')).toHaveLength(3)
  await view.get('.party-map button:nth-of-type(3)').trigger('click')
  expect(view.findAll('.map-dot')).toHaveLength(2)
  await view.get('.party-map input').setValue(true)
  expect(view.findAll('.map-dot')).toHaveLength(3)
  expect(view.text()).toContain(ended)
  expect(view.text()).toContain(solo)
  expect(view.text()).toContain('X 0')
  expect(view.text()).toContain('Y -2.5')
  expect(view.get('time').attributes('datetime')).toBe('1970-01-01T00:00:00.000Z')
  expect(view.html()).not.toMatch(/private-key|891234567|923456789/)
  view.unmount()
})

it('separates storage and searches equipment, rune and gem names for the confirmed player', async () => {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue('zh-TW')
  const lookup = vi.spyOn(content, 'queryContent').mockImplementation(async query => {
    if (query.body.case !== 'names') throw new Error('wrong query')
    const items = query.body.value.keys.map(({ key }) => ({
      status: ContentStatus.OK, text: '名稱' + key,
    }))
    return create(ContentReplySchema, {
      status: ContentStatus.OK, body: { case: 'names', value: { items } },
    })
  })
  const pinia = createPinia()
  const core = useCoreStore(pinia)
  core.combatFacts.acceptProcess(1n)
  core.combatFacts.acceptSourceStarted(1n, 1n)
  await router.push('/character')
  const view = mount(RouterView, { global: { plugins: [pinia, router] } })
  const source = { region: Region.TW, sourceGeneration: 1n }
  const who = { instanceId: 554n, characterId: 'private-key' }
  const entity = { ...who, action: EntityAction.UPSERT, kind: EntityKind.PLAYER, isLocal: true }
  core.character.apply(create(FactSchema, { ...source, body: { case: 'entity', value: entity } }))
  core.character.apply(create(FactSchema, {
    ...source, body: { case: 'inventory', value: {
      ...who, details: { wallet: {
        gold: { paid: 0n, free: 117n }, deca: { free: 400n },
        silverCoins: 9007199254740993n, guildCoins: 0n, raids: [{ code: 7, amount: 5n }],
      }, weight: 15, maxWeight: 40, rows: [
        { location: Location.WORN, rowKey: 53n, slot: 101, kind: NameKind.EQUIPMENT, sheet: 11, durability: 0, enhancement: 3,
          rune: 42, runeLevel: 2, socketCount: 2, sockets: [{ position: 1, sheet: 79 }],
          dyes: [{ position: 2, rgb: 0x123456 }] },
        { location: Location.BAG, kind: NameKind.ITEM, sheet: 17, quantity: 901n, rowKey: 49n },
        { location: Location.BAG, kind: NameKind.ITEM, sheet: 17, quantity: 9007199254740993n },
        { location: Location.SHARED, kind: NameKind.SOCKETABLE, sheet: 77, quantity: 45n },
        { location: Location.PERSONAL, kind: NameKind.EQUIPMENT, sheet: 19, quantity: 1n },
      ] },
    } },
  }))
  await vi.waitFor(() => expect(view.text()).toContain('名稱11'))
  expect(lookup).toHaveBeenCalledOnce()
  const wallet = view.get('.wallet')
  expect(wallet.get('summary').text()).toContain('貨幣')
  const entries = () => wallet.findAll('dl > div').map(row => row.text())
  expect(entries()).toEqual(expect.arrayContaining([
    '金幣117付費 0免費 117', 'DECA—付費 —免費 400',
    '銀幣9,007,199,254,740,993', '公會幣0', '深淵團本 #75',
  ]))
  expect(entries()).not.toContain('貓咪代幣0')
  core.character.apply(create(FactSchema, {
    ...source, body: { case: 'inventory', value: {
      ...who, sourceMs: 1n, itemUpdate: { change: { case: 'wallet', value: { gold: { paid: 3n } } } },
    } },
  }))
  await nextTick()
  expect(entries()).toContain('金幣120付費 3免費 117')
  expect(view.text()).toContain('貨幣最後更新')
  const inventory = view.get('.inventory')
  expect(inventory.text()).toContain('名稱rune:42')
  expect(inventory.text()).toContain('#123456')
  expect(inventory.text()).toContain('耐久 0')
  expect(inventory.text()).not.toContain('名稱19')
  await inventory.get('input').setValue('名稱79')
  expect(inventory.text()).toContain('名稱11')
  await inventory.get('input').setValue('')
  const places = inventory.findAll('button')
  await places[1]!.trigger('click')
  expect(inventory.text()).toContain('15 / 40')
  expect(inventory.text()).toContain('× 901')
  core.character.apply(create(FactSchema, {
    ...source, body: { case: 'inventory', value: {
      ...who, sourceMs: 1n, itemUpdate: { change: { case: 'row', value: {
        rowKey: 49n, location: Location.BAG, kind: NameKind.ITEM, sheet: 17, quantity: 888n,
      } } },
    } },
  }))
  await nextTick()
  expect(inventory.text()).toContain('快照後更新')
  expect(inventory.text()).toContain('× 888')
  expect(inventory.text()).not.toContain('× 901')
  const filter = inventory.get('input[type=checkbox]')
  await filter.setValue(true)
  expect(inventory.findAll('li')).toHaveLength(1)
  expect(inventory.text()).toContain('× 888')
  await places[0]!.trigger('click')
  expect(inventory.findAll('li')).toHaveLength(0)
  core.character.apply(create(FactSchema, {
    ...source, body: { case: 'inventory', value: {
      ...who, sourceMs: 2n, itemUpdate: { change: { case: 'enhancement', value: { slot: 101, count: 4 } } },
    } },
  }))
  await nextTick()
  expect(inventory.findAll('li')).toHaveLength(1)
  expect(inventory.get('li').text()).toContain('欄位強化 +4')
  expect(inventory.get('li').text()).toContain('快照後更新')
  expect(inventory.get('li').text()).toContain('名稱rune:42')
  await places[1]!.trigger('click')
  await filter.setValue(false)
  expect(inventory.findAll('li')).toHaveLength(2)
  expect(inventory.text()).toContain('× 9,007,199,254,740,993')
  await places[2]!.trigger('click')
  expect(inventory.text()).toContain('名稱19')
  expect(inventory.text()).not.toContain('名稱77')
  await places[3]!.trigger('click')
  expect(inventory.text()).toContain('名稱77')
  expect(inventory.text()).not.toContain('private-key')
  useSettingsStore(pinia).committed = {
    values: { desktop: defaults, automatic: true, field: false, locale: 'en' },
    blocked: null, invalid: [],
  }
  await nextTick()
  expect(view.get('main').attributes('lang')).toBe('en')
  expect(view.get('h1').text()).toContain('Character overview')
  expect(entries()).toContain('Gold120Paid 3Free 117')
  expect(inventory.get('input').attributes('aria-label')).toBe('Search by name or code')
  expect(inventory.text()).toContain('名稱77')
  expect(lookup).toHaveBeenCalledOnce()
  core.character.apply(create(FactSchema, {
    ...source, body: { case: 'entity', value: { ...entity, characterId: 'next' } },
  }))
  await nextTick()
  expect(view.find('.inventory').exists()).toBe(false)
  expect(view.find('.wallet').exists()).toBe(false)
  view.unmount()
})

it('resolves only the current local area and visible titles, ignoring late responses', async () => {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue('zh-TW')
  const release: (() => void)[] = []
  const names = new Map([['6/81', '港口'], ['6/82', '山谷'], ['11/female:71', '女王'], ['11/male:71', '國王']])
  vi.spyOn(content, 'queryContent').mockImplementation(async query => {
    if (query.body.case !== 'names') throw new Error('unexpected query')
    const items = query.body.value.keys.map(({kind, key}) => {
      const text = names.get(kind + '/' + key)
      return { status: text ? ContentStatus.OK : ContentStatus.MISSING, text }
    })
    await new Promise<void>(done => release.push(done))
    return create(ContentReplySchema, {
      status: ContentStatus.OK, body: { case: 'names', value: { items } },
    })
  })
  const pinia = createPinia()
  const { character, combatFacts } = useCoreStore(pinia)
  combatFacts.acceptProcess(1n)
  combatFacts.acceptSourceStarted(1n, 1n)
  await router.push('/character')
  const view = mount(RouterView, { global: { plugins: [pinia, router] } })
  const send = (body: MessageInitShape<typeof FactSchema>['body']) =>
    character.apply(create(FactSchema, { region: Region.TW, sourceGeneration: combatFacts.sourceGeneration, body }))
  const local = (id: string) => send({ case: 'entity', value: {
    instanceId: 7n, characterId: id, kind: EntityKind.PLAYER, action: EntityAction.UPSERT, isLocal: true,
  } })
  const visit = (zoneId: bigint, zoneGeneration: bigint) => {
    send({ case: 'zone', value: { zoneId, zoneGeneration } })
    send({ case: 'characterPosition', value: { instanceId: 7n, zoneGeneration } })
  }
  const titles = (keys: string[], instanceId = 7n) => send({ case: 'visibleTitles', value: { instanceId, keys } })
  local('first')
  visit(81n, 1n)
  titles(['male:71'])
  await nextTick()
  visit(82n, 2n)
  titles(['female:71', 'female:9999'])
  await nextTick()
  release.pop()?.()
  await flushPromises()
  expect(view.text()).toContain('山谷')
  expect(view.text()).toContain('女王')
  titles([], 8n)
  release.splice(0).forEach(done => done())
  await flushPromises()
  expect(view.text()).toContain('女王')
  expect(view.html()).not.toMatch(/港口|國王|female:|9999/)
  titles([])
  await nextTick()
  expect(view.text()).not.toContain('女王')
  titles(['male:71'])
  await nextTick()
  local('second')
  visit(82n, 2n)
  await nextTick()
  combatFacts.acceptSourceStarted(1n, 2n)
  character.reset()
  local('third')
  visit(82n, 2n)
  await nextTick()
  release.shift()?.()
  release.shift()?.()
  release.shift()?.()
  await flushPromises()
  expect(view.text()).not.toMatch(/國王|山谷/)
  view.unmount()
})

it('recovers from a slow catalog while the player stays in the same area', async () => {
  const pinia = createPinia()
  const { character, combatFacts } = useCoreStore(pinia)
  combatFacts.acceptProcess(1n)
  combatFacts.acceptSourceStarted(1n, 1n)
  let ready = false
  vi.spyOn(content, 'queryContent').mockImplementation(async () => ready ?
    create(ContentReplySchema, { status: ContentStatus.OK, body: { case: 'names', value: {
      items: [{ status: ContentStatus.OK, text: '山谷' }],
    } } }) : create(ContentReplySchema, { status: ContentStatus.NOT_READY }))
  await router.push('/character')
  const view = mount(RouterView, { global: { plugins: [pinia, router] } })
  const source = { region: Region.TW, sourceGeneration: 1n }
  vi.useFakeTimers()
  try {
    character.apply(create(FactSchema, { ...source, body: { case: 'entity', value: {
      instanceId: 7n, characterId: 'first', kind: EntityKind.PLAYER, action: EntityAction.UPSERT, isLocal: true,
    } } }))
    character.apply(create(FactSchema, { ...source, body: { case: 'zone', value: { zoneId: 9n, zoneGeneration: 1n } } }))
    character.apply(create(FactSchema, { ...source, body: { case: 'characterPosition', value: { instanceId: 7n, zoneGeneration: 1n } } }))
    await nextTick()
    await vi.advanceTimersByTimeAsync(5100)
    expect(view.text()).not.toContain('山谷')
    ready = true
    await vi.advanceTimersByTimeAsync(5000)
    expect(view.text()).toContain('山谷')
  } finally {
    view.unmount()
    vi.useRealTimers()
  }
})
