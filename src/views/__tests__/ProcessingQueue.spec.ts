import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { nextTick } from 'vue'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { deserialize, serialize } from '../../remote'
import { defaults } from '../../settings/client'
import { useSettingsStore } from '../../stores/settings'
import { useCoreStore } from '../../stores/core'
import * as content from '../../core/content'
import {
  ContentReplySchema, ContentStatus, EntityAction, EntityKind, FactSchema, PageKind,
  PersonalProgressSchema, RecipeItemKind, Region,
} from '../../proto/gen/mmk_pb'
import CharacterView from '../CharacterView.vue'
import ProgressView from '../ProgressView.vue'

const base = 1_700_000_000_000n
const job = { key: 37n, count: 0n, timeRaw: base, other: 600_000_000n, finishMs: base + 180_000n }
const owner = { characterId: '1', instanceId: 1n }
const entity = { ...owner, isLocal: true, kind: EntityKind.PLAYER, action: EntityAction.UPSERT }

beforeEach(() => {
  setActivePinia(createPinia())
  useSettingsStore().committed = {
    values: { desktop: defaults, automatic: true, field: false, locale: 'zh-TW' },
    invalid: [], blocked: null,
  }
  vi.spyOn(content, 'queryContent').mockResolvedValue(create(ContentReplySchema, { status: ContentStatus.MISSING }))
})
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

function source(live = false) {
  const core = useCoreStore()
  core.combatFacts.acceptProcess(1n)
  core.combatFacts.acceptSourceStarted(1n, 1n)
  core.character.sourceLive = live
  function send(body: MessageInitShape<typeof FactSchema>['body'], ms = base) {
    core.character.apply(create(FactSchema, { region: Region.TW, sourceGeneration: 1n, tsNs: ms * 1_000_000n, body }))
  }
  send({ case: 'entity', value: entity })
  function inventory(work: MessageInitShape<typeof PersonalProgressSchema>['work'], sourceMs = base, facilityUpdate?: bigint) {
    send({ case: 'inventory', value: { ...owner, liveCapture: live, sourceMs, facilityUpdate, progress: { work } } })
  }
  inventory([job])
  return { core, send, inventory }
}

async function openWork() {
  const view = mount(CharacterView, { global: { stubs: { RouterLink: true, PartyMap: true } } })
  await view.getComponent(ProgressView).findAll('nav button')[8]!.trigger('click')
  return view
}

it.each(['zh-TW', 'ja', 'en'] as const)('shows each stage in %s without rounding a running job up to full progress', async locale => {
  const settings = useSettingsStore()
  settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
  const view = mount(ProgressView, { props: {
    sourceMs: base + 119_999n, progress: create(PersonalProgressSchema, { work: [job] }),
  } })
  await view.findAll('nav button')[8]!.trigger('click')
  const row = view.get('tbody tr')
  expect(view.text()).toMatch(/金屬熔煉|金属製錬|Metal smelting/)
  expect(row.text()).toMatch(/排隊|待機|Queued/)
  expect(row.get('[data-work-start]').text()).toContain(new Date(Number(base + 120_000n)).toLocaleString(locale, {
    year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hour12: false,
  }))
  for (const [offset, percent] of [[120_000n, '0'], [150_000n, '50'], [179_999n, '99']] as const) {
    await view.setProps({ sourceMs: base + offset })
    expect(row.get('progress').attributes('value')).toBe(percent)
    expect(row.get('progress').attributes('aria-label')).toContain('37')
    expect(row.text()).toMatch(/加工中|Processing/)
  }
  expect(row.text()).toMatch(/1秒|1s/)
  await view.setProps({ sourceMs: job.finishMs })
  expect(row.text()).toMatch(/待確認|確認待ち|awaiting confirmation/)
  view.unmount()
})

it('keeps only the trusted countdown if the individual start or reference is unavailable', async () => {
  const work = [
    ...[undefined, 0n, -1n, 19_999n, 9_223_372_036_854_775_807n].map(other => ({ ...job, other })),
    ...[undefined, base + 120_001n, 946_684_799_999n].map(timeRaw => ({ ...job, timeRaw })),
    ...[undefined, base - 1n, 4_102_444_800_000n].map(finishMs => ({ ...job, finishMs })),
  ]
  const view = mount(ProgressView, { props: { progress: create(PersonalProgressSchema, { work }), sourceMs: base + 150_000n } })
  await view.findAll('nav button')[8]!.trigger('click')
  expect(view.findAll('tbody tr')).toHaveLength(11)
  expect(view.findAll('progress')).toHaveLength(0)
  expect(view.findAll('tbody tr').slice(0, 8).every(row => row.text().includes('30秒'))).toBe(true)
  for (const sourceMs of [undefined, -1n, 0n, 946_684_799_999n, 4_102_444_800_000n]) {
    await view.setProps({ sourceMs, progress: create(PersonalProgressSchema, { work: [job] }) })
    expect(view.get('tbody').text()).not.toMatch(/排隊|加工中|待確認|\d+秒|%/)
  }
  view.unmount()
})

it('groups in first-seen order, preserves duplicates, and searches only matching public names', async () => {
  const { inventory } = source()
  const extra = { ...job, key: 77n }
  inventory([job, { ...extra, count: 6n }, { ...job, finishMs: base + 240_000n }, ...[1n, 2n, 3n, 4n, 5n, undefined].map(count => ({ ...extra, count }))])
  vi.mocked(content.queryContent).mockImplementation(async query => {
    const q = query.body
    if (q.case === 'page' && q.value.kind === PageKind.PROCESSING_RECIPE)
      return create(ContentReplySchema, { status: ContentStatus.OK, revision: 2n, body: { case: 'page', value: {
        items: [{ body: { case: 'processingRecipe', value: { key: '37', product: { kind: RecipeItemKind.ITEM, key: '4' } } } }],
      } } })
    return create(ContentReplySchema, { status: ContentStatus.OK, revision: 2n, body: { case: 'names', value: {
      items: [{ status: ContentStatus.OK, text: 'Alloy' }],
    } } })
  })
  const view = await openWork()
  await flushPromises()
  const groups = view.findAll('caption').map(c => c.text())
  expect(groups).toHaveLength(8)
  expect(groups[0]).toContain('金屬熔煉')
  expect(groups[1]).toContain('6')
  expect(groups.slice(1).join()).not.toContain('金屬')
  expect(groups.slice(2, 7).join()).toMatch(/木.*布.*皮.*草.*食/)
  await view.get('input[type=search]').setValue('alloy')
  const rows = view.findAll('tbody tr')
  expect(rows).toHaveLength(2)
  expect(rows[0]!.text()).toContain('3分 0秒')
  expect(rows[1]!.text()).toContain('4分 0秒')
  await view.get('input[type=search]').setValue('77')
  expect(view.findAll('tbody tr')).toHaveLength(7)
  expect(view.get('tbody').text()).not.toContain('Alloy')
  view.unmount()
})

it.each([base, 0n, 4_102_444_800_000n, base + 151_000n])('never loses a later trusted observation in shared replay at EOF %s', async eof => {
  vi.useFakeTimers()
  const { core, send } = source()
  send({ case: 'zone', value: { zoneGeneration: 1n } }, base + 150_000n)
  send({ case: 'zone', value: { zoneGeneration: 2n } }, 4_102_444_800_000n)
  core.character.endSource(eof * 1_000_000n)
  const shared = serialize(core.sharedCharacter())
  setActivePinia(createPinia())
  const receiver = useCoreStore()
  useSettingsStore().committed = {
    values: { desktop: defaults, automatic: true, field: false, locale: 'zh-TW' }, invalid: [], blocked: null,
  }
  receiver.receiveCharacter(deserialize(shared))
  const view = await openWork()
  await vi.advanceTimersByTimeAsync(5_000)
  expect(view.get('tbody').text()).toContain(eof === base + 151_000n ? '29秒' : '30秒')
  receiver.receiveCharacter(null)
  await nextTick()
  expect(view.find('tbody').exists()).toBe(false)
  view.unmount()
})

it('replaces just the changed facility, including same-ms clear, reorder, reschedule and removal', async () => {
  const { inventory } = source()
  const at = base + 150_000n
  inventory([job, { ...job, count: 1n, key: 58n }], at)
  const view = await openWork()
  expect(view.get('tbody').text()).toContain('30秒')
  inventory([], at, 0n)
  await nextTick()
  expect(view.findAll('tbody tr')).toHaveLength(1)
  expect(view.get('tbody').text()).toContain('58')
  inventory([{ ...job, finishMs: base + 210_000n }, { ...job, finishMs: base + 165_000n }], at, 0n)
  inventory([], at - 1n, 0n)
  await nextTick()
  const rows = view.findAll('tbody tr')
  expect(rows).toHaveLength(3)
  expect(rows[0]!.text()).toContain('1分 0秒')
  expect(rows[1]!.text()).toContain('15秒')
  view.unmount()
})

it('uses only a valid live clock, resists rollback across navigation and releases it on player changes', async () => {
  vi.useFakeTimers()
  vi.setSystemTime(Number(base + 150_000n))
  const { core, send } = source(true)
  let view = await openWork()
  const shared = serialize(core.sharedCharacter())
  await vi.advanceTimersByTimeAsync(1000)
  expect(view.get('tbody').text()).toContain('29秒')
  vi.setSystemTime(4_102_444_800_000)
  await vi.advanceTimersByTimeAsync(1000)
  expect(view.get('tbody').text()).toContain('29秒')
  view.unmount()
  vi.setSystemTime(Number(base + 120_000n))
  view = await openWork()
  await vi.advanceTimersByTimeAsync(1000)
  expect(view.get('tbody').text()).toContain('29秒')
  expect(serialize(core.sharedCharacter())).toBe(shared)
  send({ case: 'entity', value: { ...entity, characterId: '2' } })
  send({ case: 'inventory', value: { ...owner, characterId: '2', sourceMs: base, liveCapture: true, progress: { work: [job] } } })
  await nextTick()
  expect(view.get('tbody').text()).toContain('59秒')
  core.character.invalidate()
  await nextTick()
  expect(view.find('tbody').exists()).toBe(false)
  view.unmount()
})

it('keeps a replay static even if the snapshot claims live capture', async () => {
  vi.useFakeTimers()
  vi.setSystemTime(Number(base + 150_000n))
  const { core } = source(true)
  core.character.sourceLive = false
  const view = await openWork()
  await vi.advanceTimersByTimeAsync(5_000)
  expect(view.get('tbody').text()).toContain('3分 0秒')
  view.unmount()
})

it('keeps a valid snapshot ahead of late facts and invalid clocks, then releases it on logout', async () => {
  const { inventory, send } = source()
  inventory([job], base + 150_000n)
  inventory([job], 4_102_444_800_000n, 0n)
  const view = await openWork()
  expect.soft(view.get('tbody').text()).toContain('30秒')
  inventory([], base + 150_001n, 0n)
  await nextTick()
  expect(view.find('.queues').exists()).toBe(false)
  send({ case: 'entity', value: { ...entity, action: EntityAction.REMOVE } })
  send({ case: 'entity', value: entity })
  inventory([job])
  await nextTick()
  expect(view.get('tbody').text()).toContain('3分 0秒')
  view.unmount()
})

const invalid = 4_102_444_800_000n
it.each([
  ['first full', invalid, invalid],
  ['later full', invalid, invalid],
  ['inner only', invalid, base],
  ['outer only', base, invalid],
  ['mission', invalid, invalid],
] as const)('processes newer queue changes after an out-of-range clock (%s)', async (scenario, sourceMs, eventMs) => {
  const { core, send } = source()
  if (scenario === 'first full') {
    core.character.invalidate()
    send({ case: 'entity', value: entity })
  }
  send({ case: 'inventory', value: { ...owner, sourceMs, missionUpdate: scenario === 'mission', progress: { work: [job] } } }, eventMs)
  const view = await openWork()
  expect(view.get('tbody').text()).toContain('#37')
  const at = base + 1_000n
  const event = (ms: bigint, work: typeof job[], facilityUpdate?: bigint, offset = 0n) => {
    core.character.apply(create(FactSchema, { region: Region.TW, sourceGeneration: 1n, tsNs: ms * 1_000_000n + offset,
      body: { case: 'inventory', value: { ...owner, sourceMs: ms, facilityUpdate, progress: { work } } },
    }))
  }
  event(at, [], 0n)
  await nextTick()
  expect.soft(view.find('tbody').exists()).toBe(false)
  event(at, [{ ...job, finishMs: base + 240_000n }], 0n)
  event(base, [], 0n)
  await nextTick()
  expect.soft(view.find('tbody').text()).toContain('3分 59秒')
  event(at + 1n, [{ ...job, count: 1n, key: 52n }], undefined, 2n)
  event(at + 1n, [job], undefined, 1n)
  event(at, [job])
  await nextTick()
  expect.soft(view.find('caption').text()).toContain('木材加工')
  const payload = serialize(core.sharedCharacter())
  expect(payload).not.toMatch(/workFullNs|workUpdateMs/)
  view.unmount()
  setActivePinia(createPinia())
  const receiver = useCoreStore()
  receiver.receiveCharacter(deserialize(payload))
  expect(receiver.character.inventory?.progress?.work).toMatchObject([{ count: 1n, key: 52n }])
})

it('recovers only work after a bad clock and never rolls back a newer valid inventory or mission', () => {
  const { core, send } = source()
  const at = base + 2_000n
  send({ case: 'inventory', value: { ...owner, sourceMs: at, gold: 42n, progress: { work: [job] } } }, at)
  send({ case: 'inventory', value: { ...owner, sourceMs: invalid, missionUpdate: true, progress: { daily: [{ key: 9n }] } } }, invalid)
  const before = core.character.inventory
  send({ case: 'inventory', value: { ...owner, sourceMs: base, facilityUpdate: 0n, progress: {} } }, base)
  expect(core.character.inventory?.progress?.work).toHaveLength(1)
  send({ case: 'inventory', value: { ...owner, sourceMs: at + 1n, gold: 99n, progress: {} } }, at + 1n)
  expect(core.character.inventory?.progress?.work).toHaveLength(0)
  expect(core.character.inventory?.gold).toBe(42n)
  expect(core.character.inventory?.progress?.daily).toEqual(before?.progress?.daily)
  expect(core.character.inventory?.sourceMs).toBe(before?.sourceMs)
  send({ case: 'inventory', value: { ...owner, sourceMs: at, gold: 1n, progress: { work: [job] } } }, at)
  expect(core.character.inventory?.progress?.work).toHaveLength(0)
  expect(core.character.inventory?.gold).toBe(42n)
})

it('keeps the visible queue safe from an older update when another connection enters a zone', () => {
  const { core, send, inventory } = source()
  inventory([job], base + 1_000n)
  send({ case: 'zone', value: { zoneGeneration: 1n } }, base + 2_000n)
  inventory([], base, 0n)
  expect(core.character.inventory?.progress?.work).toHaveLength(1)
  inventory([], base + 1_000n, 0n)
  expect(core.character.inventory?.progress?.work).toHaveLength(0)
})
