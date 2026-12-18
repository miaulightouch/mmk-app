import { create } from '@bufbuild/protobuf'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { nextTick } from 'vue'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import * as client from '../../core/client'
import {
  ContentReplySchema, ContentStatus, EntityAction, EntityKind, FactSchema,
  InventoryDetails_Location as Location, NameKind, PageKind, Region, type Response,
} from '../../proto/gen/mmk_pb'
import { serialize, deserialize } from '../../remote'
import { useCoreStore } from '../../stores/core'
import CharacterView from '../CharacterView.vue'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())
beforeEach(() => {
  setActivePinia(createPinia())
  useCoreStore().combatFacts.acceptSourceStarted(1n, 1n)
  vi.spyOn(client, 'request').mockRejectedValue(new Error('offline'))
})

const first = { characterId: 'local', accountId: 'first', instanceId: 1n }
const places = [Location.WORN, Location.BAG, Location.PERSONAL, Location.SHARED]

function player({ accountId, ...keys } = first, action = EntityAction.UPSERT) {
  return create(FactSchema, {
    region: Region.TW, accountId, sourceZone: 1n, body: { case: 'entity', value: {
      ...keys, kind: EntityKind.PLAYER, isLocal: true, action,
    } },
  })
}

function snapshot({ accountId, ...keys } = first, sheet = 17) {
  const row = { key: BigInt(sheet), claimed: false }
  return create(FactSchema, {
    region: Region.TW, accountId, body: { case: 'inventory', value: {
      ...keys, details: { rows: places.map((location, i) => ({
        location, sheet, rowKey: BigInt(i + 1), kind: NameKind.ITEM, quantity: 1n,
      })) },
      progress: { daily: [row], weekly: [row], questsReady: true, quests: [{ ...row, partTimeId: 11, questInstance: 1n }], shops: [row] },
    } },
  })
}

function show(who = first) {
  const core = useCoreStore()
  core.character.apply(player(who))
  core.character.apply(snapshot(who))
  const view = mount(CharacterView, { global: { stubs: { RouterLink: true } } })
  const fields = () => view.findAll<HTMLInputElement>('input[type=search]')
  const values = () => fields().map(field => field.element.value)
  async function search(text = '17') {
    expect(fields()).toHaveLength(2)
    for (const field of fields()) await field.setValue(text)
    expect(values()).toEqual([text, text])
  }
  return { core, view, fields, values, search }
}

it.each([
  ['daily / equipped', 0, 0, { ...first, characterId: 'other' }],
  ['weekly / bag', 1, 1, { ...first, instanceId: 2n }],
  ['quests / personal', 2, 2, { ...first, accountId: 'second', characterId: 'other' }],
  ['shops / shared', 7, 3, { ...first, accountId: 'second' }],
  ['revoked account', 0, 3, { ...first, accountId: '' }],
] as const)('clears both searches in one frame, preserving tabs and preferences for %s', async (_, tab, place, who) => {
  const { core, view, search, values } = show()
  await view.findAll('nav button')[tab]!.trigger('click')
  await view.findAll('.places button')[place]!.trigger('click')
  for (const checkbox of view.findAll('.filters input[type=checkbox]')) await checkbox.setValue(true)
  await search()
  expect(view.get('tbody').text()).toContain('17')
  expect(view.get('.inventory li').text()).toContain('#17')
  core.character.apply(player(who))
  core.character.apply(snapshot(who, 28))
  core.character.apply(snapshot(first, 39))
  await nextTick()
  expect(values()).toEqual(['', ''])
  expect(view.get('tbody').text()).toContain('28')
  expect(view.get('.inventory li').text()).toContain('#28')
  expect(view.findAll('nav button')[tab]!.attributes('aria-pressed')).toBe('true')
  expect(view.findAll('.places button')[place]!.attributes('aria-pressed')).toBe('true')
  if (tab === 0)
    expect(view.findAll<HTMLInputElement>('.filters input[type=checkbox]').map(c => c.element.checked)).toEqual([true, true])
})

it('retires in-progress composition, searches and snapshot-only filters even on immediate re-entry', async () => {
  const { core, view, fields, search, values } = show()
  const { accountId, ...keys } = first
  function update() {
    core.character.apply(create(FactSchema, { region: Region.TW, accountId, body: {
      case: 'inventory', value: { ...keys, itemUpdate: { change: { case: 'row', value: {
        rowKey: 2n, location: Location.BAG, sheet: 17, kind: NameKind.ITEM, quantity: 2n,
      } } } },
    } }))
  }
  update()
  await nextTick()
  await view.get('.inventory input[type=checkbox]').setValue(true)
  await search()
  const composing = fields()
  for (const field of composing) {
    await field.trigger('compositionstart')
    field.element.value = '未完成'
    await field.trigger('input')
  }
  core.character.apply(player(first, EntityAction.REMOVE))
  core.character.apply(player())
  core.character.apply(snapshot())
  update()
  await nextTick()
  expect(values()).toEqual(['', ''])
  for (const field of composing) await field.trigger('change')
  expect(values()).toEqual(['', ''])
  expect(view.get<HTMLInputElement>('.inventory input[type=checkbox]').element.checked).toBe(false)
  expect(view.findAll('.inventory li')).toHaveLength(1)
})

it('clears both searches after player loss with and without an intervening render', async () => {
  const { core, fields, search, values } = show()
  await search()
  core.character.invalidate()
  const other = { ...first, accountId: 'second' }
  core.character.apply(player(other))
  core.character.apply(snapshot(other))
  await nextTick()
  expect(values()).toEqual(['', ''])
  await search()
  core.character.apply(player())
  await nextTick()
  expect(fields()).toHaveLength(0)
  core.character.apply(snapshot())
  await nextTick()
  expect(values()).toEqual(['', ''])
})

it('keeps editing through account confirmation, replay updates, repeated snapshots and late lookups', async () => {
  const anonymous = { ...first, accountId: '' }
  const replies: ((r: Response['body']) => void)[] = []
  vi.mocked(client.request).mockImplementation(async request => {
    if (request.case !== 'content' || request.value.body.case !== 'names') throw new Error('offline')
    return new Promise(resolve => { replies.push(resolve) })
  })
  function reply(region: Region, text: string) {
    replies.shift()!({ case: 'content', value: create(ContentReplySchema, {
      region, sourceGeneration: 1n, status: ContentStatus.OK,
      body: { case: 'names', value: { items: [{ status: ContentStatus.OK, text }] } },
    }) })
  }
  const { core, view, fields, values, search } = show(anonymous)
  const { accountId, ...keys } = first
  const original = fields().map(f => f.element)
  await search('1')
  core.character.apply(player())
  await nextTick()
  expect(core.character.accountKnown).toBe(true)
  expect(values()).toEqual(['1', '1'])
  core.character.apply(create(FactSchema, { region: Region.TW, accountId, body: {
    case: 'inventory', value: { ...keys, missionUpdate: true, progress: { daily: [{ key: 17n, count: 3n }] } },
  } }))
  core.character.apply(create(FactSchema, { region: Region.TW, accountId, body: {
    case: 'inventory', value: { ...keys, itemUpdate: { change: { case: 'weight', value: 5 } } },
  } }))
  await nextTick()
  expect(core.character.inventory?.details?.weight).toBe(5)
  expect(view.get('tbody').text()).toContain('3')
  expect(values()).toEqual(['1', '1'])
  core.character.apply(player())
  core.character.apply(snapshot(first, 18))
  await nextTick()
  reply(Region.TW, 'old')
  reply(Region.JP, 'wrong')
  await flushPromises()
  expect(view.get('.inventory li').text()).toContain('#18')
  await view.get('.inventory p button').trigger('click')
  reply(Region.TW, 'new')
  await flushPromises()
  expect(view.get('.inventory li').text()).toContain('new')
  core.character.apply(snapshot(first, 18))
  core.character.ended = true
  await nextTick()
  expect(values()).toEqual(['1', '1'])
  fields().forEach((field, i) => expect(field.element).toBe(original[i]))
})

it('resets personal job search and state on a new recording, preserving them on the same snapshot', async () => {
  const job = { key: 'Job_A', category: 'Special', difficulty: 'Easy', objective: '採集', partTimeId: 11 }
  vi.mocked(client.request).mockImplementation(async request => {
    if (request.case !== 'content' || request.value.body.case !== 'page' ||
      request.value.body.value.kind !== PageKind.PART_TIME_JOB) throw new Error('offline')
    return { case: 'content', value: create(ContentReplySchema, {
      region: Region.TW, sourceGeneration: request.value.sourceGeneration, status: ContentStatus.OK,
      body: { case: 'page', value: { items: [{ body: { case: 'partTimeJob', value: job } }] } },
    }) }
  })
  const { core, view, values } = show()
  await view.get('[data-my-jobs]').trigger('click')
  await flushPromises()
  const state = () => view.get<HTMLSelectElement>('.my-jobs select')
  await view.get('.my-jobs input').setValue('Job_A')
  await state().setValue('pending')
  core.character.apply(snapshot())
  await nextTick()
  expect(values()).toEqual(['Job_A', ''])
  expect(state().element.value).toBe('pending')
  core.combatFacts.acceptSourceStarted(1n, 2n)
  await flushPromises()
  expect(values()).toEqual(['', ''])
  expect(state().element.value).toBe('all')
})

it('keeps searches local through shared refreshes and retires them on source, process or region changes', async () => {
  const { core, values, search } = show()
  const shared = serialize(core.character)
  function refresh(process: bigint, source: bigint, region: Region) {
    core.character.reset()
    core.combatFacts.acceptSourceStarted(process, source)
    Object.assign(core.character, deserialize(shared), { region })
  }
  await search('private')
  expect(serialize(core.character)).toBe(shared)
  refresh(1n, 1n, Region.TW)
  await nextTick()
  expect(values()).toEqual(['private', 'private'])
  for (const [process, source, region] of [[1n, 2n, Region.TW], [2n, 2n, Region.TW], [2n, 2n, Region.JP]] as const) {
    refresh(process, source, region)
    await nextTick()
    expect(values()).toEqual(['', ''])
    await search()
  }
})
