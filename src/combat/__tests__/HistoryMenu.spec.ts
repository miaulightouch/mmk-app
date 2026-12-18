import { invoke } from '@tauri-apps/api/core'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { RouterView } from 'vue-router'
import router from '../../router'
import { useCoreStore } from '../../stores/core'
import { useCombatStore } from '../../stores/combat'
import { combatClient as api, type Entry, type Query } from '../client'
import { at, sample } from './fixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn<typeof invoke>() }))
enableAutoUnmount(afterEach)

const record: Entry = {
  id: '9007199254740997', version: '9', savedNs: '1721000000000000000',
  firstNs: at(1), endNs: at(16), throughNs: at(22), damage: '120', dps: 8, complete: true,
}
const target = { saved: record.id }
const hit = {
  kind: 'hit' as const, hitId: '7', tsNs: at(1), ingestOrder: '8', revision: 1,
  targetInstanceId: null, attackerInstanceId: null, damage: '100', shieldAbsorbed: null,
  estimated: false, countable: true, sourceKind: 0, sourceId: null, flags: [],
}
const selector = { target, version: '9', firstTsNs: at(1), firstIngestOrder: '8' }
function playback(q: Query) {
  const early = !!q.playheadNs && BigInt(q.playheadNs) < BigInt(at(22))
  const damage = early ? '100' : '120'
  const metrics = {
    damage, estimatedDamage: null, shieldAbsorbed: null, hits: 1, casts: 0, dps: null,
    share: null, critical: null, combo: null, followUp: null, strong: null,
  }
  return sample({
    target, version: '9', encounter: q.encounter, latestEncounter: selector, range: q.range ?? null,
    observedThroughNs: q.playheadNs ?? at(22), lastTsNs: at(1), ended: !early,
    stats: { ...metrics, players: [], skills: [], ranking: null, unattributed: metrics },
    analysis: {
      startNs: at(1), endNs: early ? q.playheadNs! : at(16), durationNs: null, end: null, localInstanceId: null,
      points: [{ ...hit, damage, skillId: null, playerInstanceId: null, localInstanceId: null }],
    },
  })
}

let current = sample()
let entries: Entry[]
beforeEach(async () => {
  setActivePinia(createPinia())
  useCombatStore().locale = 'en'
  await router.push('/')
  current = sample({ accountConfirmed: true })
  entries = [record]
  vi.mocked(invoke).mockReset().mockImplementation(async <T>(name: string, args?: unknown) => {
    const input = args as { request: Query; id: string; version: string; playheadNs?: string }
    let result: unknown
    switch (name) {
      case 'combat_current': result = current; break
      case 'combat_query': result = 'saved' in input.request.target ? playback(input.request) : current; break
      case 'combat_hit': {
        const h = { ...hit, damage: input.playheadNs ? '100' : '120' }
        result = { target, version: '9', current: h, revisions: [h] }
        break
      }
      case 'history_list': result = entries; break
      case 'history_remove': {
        result = entries.some(x => x.id === input.id && x.version === input.version)
        if (result) entries = entries.filter(x => x.id !== input.id)
        break
      }
      case 'history_export': result = entries.some(x => x.id === input.id && x.version === input.version); break
      default: throw new Error('unexpected command')
    }
    return result as T
  })
})
afterEach(() => vi.restoreAllMocks())

async function open() {
  const view = mount(RouterView, { global: { plugins: [router] } })
  await flushPromises()
  await view.get('[aria-controls=recordings]').trigger('click')
  await flushPromises()
  return view
}

it('unknown account stays session only', async () => {
  current = sample({ accountConfirmed: false })
  const view = await open()
  const menu = view.get('#recordings')
  const canReview = menu.find('[data-testid=current-record]').exists()
  expect(canReview).toBe(true)
  expect(menu.text()).toContain('Session only')
  expect(menu.findAll('button')).toHaveLength(1)
  expect(menu.findAll('button').some(b => /save/i.test(b.text()))).toBe(false)
  expect(vi.mocked(invoke).mock.calls.some(([name]) => name.startsWith('history_'))).toBe(false)
  await menu.get('button').trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.path).toBe('/analysis')
})

it.each(['remove', 'export'])('reloads a replaced record and requires a new selection before %s', async action => {
  const view = await open()
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  await view.get('[aria-controls=recordings]').trigger('click')
  await flushPromises()
  await view.get('.more').trigger('click')
  if (action === 'remove') await view.get('.remove').trigger('click')
  entries = [{ ...record, version: '10', damage: '135' }]
  await view.get('.' + action).trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('history_' + action, { id: record.id, version: '9' })
  expect(view.get('.saved .review').text()).toContain('135')
  expect(view.get('#recordings').text()).toContain('Select it again')
  expect(view.find('dialog').exists()).toBe(false)
  expect(useCombatStore().saved).toBeNull()
  await view.get('.more').trigger('click')
  if (action === 'remove') await view.get('.remove').trigger('click')
  await view.get('.' + action).trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('history_' + action, { id: record.id, version: '10' })
  expect(view.find('.saved .review').exists()).toBe(action === 'export')
  expect(view.get('#recordings').text()).toContain(action === 'export' ? 'CSV exported' : 'No saved encounters')
})

it.each(['stale', 'notFound', 'unavailable'])('refreshes the menu when replay initially fails with %s', async error => {
  const view = await open()
  entries = [{ ...record, version: '10', damage: '135' }]
  vi.spyOn(api, 'query').mockRejectedValueOnce(error)
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  const store = useCombatStore()
  await store.refresh()
  expect(store.page).toBeNull()
  expect(store.saved).toBeNull()
  expect(view.get('#recordings').text()).toContain(error === 'unavailable' ? 'Read failed' : 'Select it again')
  expect(view.get('.saved .review').text()).toContain('135')
  await view.get('[data-testid=current-record]').trigger('click')
  await flushPromises()
  expect(store.page?.target).toEqual(current.target)
  expect(view.text()).not.toContain('Select it again')
})

it.each(['seek', 'list', 'detail'])('requires reselection when a record changes during %s', async step => {
  const view = await open()
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  const store = useCombatStore()
  expect(store.page?.target).toEqual(target)
  entries = [{ ...record, version: '10', damage: '135' }]
  if (step === 'seek') {
    vi.spyOn(api, 'query').mockRejectedValueOnce('stale')
    await store.seek(BigInt(at(5)), true)
  } else if (step === 'detail') {
    vi.spyOn(api, 'hit').mockRejectedValueOnce('notFound')
    await store.inspectHit('7')
  } else await view.get('[aria-controls=recordings]').trigger('click')
  await flushPromises()
  expect(store.playing).toBe(false)
  expect(store.page).toBeNull()
  expect(store.detail).toBeNull()
  expect(view.get('#recordings').text()).toContain('Select it again')
  expect(view.get('.saved .review').text()).toContain('135')
})

it('reports a transient current summary failure without hiding history', async () => {
  const view = mount(RouterView, { global: { plugins: [router] } })
  await flushPromises()
  vi.spyOn(api, 'query').mockRejectedValueOnce('unavailable')
  await view.get('[aria-controls=recordings]').trigger('click')
  await flushPromises()
  expect(view.get('#recordings').text()).toContain('Read failed')
  useCombatStore().locale = 'zh-TW'
  await flushPromises()
  expect(view.get('#recordings').text()).toContain('讀取失敗')
  expect(view.get('.saved .review').text()).toContain('120')
})

it('deleted playback cannot be exported', async () => {
  const view = await open()
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  const store = useCombatStore()
  expect(store.page?.target).toEqual(target)
  expect(router.currentRoute.value.path).toBe('/analysis')
  await view.get('[aria-controls=recordings]').trigger('click')
  await flushPromises()
  await view.get('[aria-label="More actions"]').trigger('click')
  await view.get('.remove').trigger('click')
  expect(view.get('.remove').text()).toContain('Confirm')
  expect(store.page?.target).toEqual(target)
  await view.get('.remove').trigger('click')
  await flushPromises()
  expect(store.page?.target).toEqual(current.target)
  expect(await api.exportNumbers(record.id, record.version)).toBe(false)
  expect(invoke).toHaveBeenCalledWith('history_export', { id: record.id, version: record.version })
})

it('uses the receipt prefix for the encounter, selections and hit detail, retaining the full replay bounds', async () => {
  const view = await open()
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  const store = useCombatStore()
  expect(store.first).toBe(BigInt(at(1)))
  expect(store.last).toBe(BigInt(at(22)))
  expect(store.encounter?.stats.damage).toBe('120')
  await view.get('#tab-hit').trigger('click')
  await flushPromises()
  expect(store.detail?.current.damage).toBe('120')
  await store.seek(BigInt(at(5)))
  await flushPromises()
  expect(store.encounter?.stats.damage).toBe('100')
  expect(store.detail?.current.damage).toBe('100')
  expect(invoke).toHaveBeenCalledWith('combat_hit', { target, version: '9', hitId: '7', playheadNs: at(5) })
  await store.select({ startNs: at(1), endNs: at(3) })
  expect(store.encounter?.range).toEqual({ startNs: at(1), endNs: at(3) })
  expect(store.encounter?.stats.damage).toBe('100')
  expect(store.last).toBe(BigInt(at(22)))
  await store.latest()
  await flushPromises()
  expect(store.detail?.current.damage).toBe('120')
})

it('drops a late list and invalidates a saved view when authority disappears within the same generation', async () => {
  const view = await open()
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  const delayed = Promise.withResolvers<Entry[]>()
  vi.spyOn(api, 'list').mockReturnValueOnce(delayed.promise)
  await view.get('[aria-controls=recordings]').trigger('click')
  current = sample({ accountConfirmed: false })
  const store = useCombatStore()
  await store.refresh()
  delayed.resolve([record])
  await flushPromises()
  expect(view.find('.saved .review').exists()).toBe(false)
  expect(store.source?.target).toEqual(current.target)
  expect(store.encounter).toBeNull()
  expect(store.detail).toBeNull()
})

it('retires a saved page and list when the same source confirms a new visit between probes', async () => {
  current = sample({ accountConfirmed: true, historyVisit: '1' })
  const view = await open()
  expect(view.get('.sourcebar strong').text()).toContain('Verified account')
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  await view.get('[aria-controls=recordings]').trigger('click')
  await flushPromises()
  const store = useCombatStore()
  expect(store.saved?.id).toBe(record.id)
  expect(view.find('.saved .review').exists()).toBe(true)
  current = sample({ accountConfirmed: true, historyVisit: '2' })
  await store.refresh()
  await flushPromises()
  expect(store.saved).toBeNull()
  expect(view.find('.saved .review').exists()).toBe(false)
  expect(store.source?.target).toEqual(current.target)
})

it('immediately drops saved data at a process restart before the new source starts', async () => {
  const core = useCoreStore()
  core.combatFacts.acceptSourceStarted(1n, 1n)
  const view = await open()
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  const store = useCombatStore()
  expect(store.saved?.id).toBe(record.id)
  core.combatFacts.acceptProcess(2n)
  expect(store.page).toBeNull()
  expect(store.saved).toBeNull()
})

it('ignores a delayed replay after switching to another confirmed session', async () => {
  const view = await open()
  const delayed = Promise.withResolvers<ReturnType<typeof sample>>()
  vi.spyOn(api, 'query').mockReturnValueOnce(delayed.promise)
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  current = sample({ accountConfirmed: true, target: { session: { process: '1', source: '2' } } })
  const store = useCombatStore()
  const update = store.refresh()
  await flushPromises()
  expect(store.saved).toBeNull()
  delayed.resolve(playback({ target }))
  await update
  expect(store.page?.target).toEqual(current.target)
  expect(store.encounter).toBeNull()
})

it.each(['list', 'dialog'])('keeps the latest account probe when an older hit fails before the %s closes', async pending => {
  current = sample({ accountConfirmed: true, historyVisit: '1' })
  const view = await open()
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  const store = useCombatStore()
  const detail = Promise.withResolvers<Awaited<ReturnType<typeof api.hit>>>()
  vi.spyOn(api, 'hit').mockReturnValueOnce(detail.promise)
  const inspection = store.inspectHit('7')
  const delayed = Promise.withResolvers<Entry[]>()
  if (pending === 'list') vi.spyOn(api, 'list').mockReturnValueOnce(delayed.promise)
  await view.get('[aria-controls=recordings]').trigger('click')
  await flushPromises()
  if (pending === 'dialog') {
    await view.get('.more').trigger('click')
    await view.get('.remove').trigger('click')
    expect(view.find('dialog').exists()).toBe(true)
  }
  const probe = Promise.withResolvers<ReturnType<typeof sample>>()
  vi.spyOn(api, 'current').mockReturnValueOnce(probe.promise)
  const refreshing = store.refresh()
  detail.reject('notFound')
  await inspection
  expect(store.reviewError).toBe('recordChanged')
  current = pending === 'list'
    ? sample({ accountConfirmed: false, historyVisit: '1' })
    : sample({ accountConfirmed: true, historyVisit: '2' })
  probe.resolve(current)
  await refreshing
  delayed.resolve([record])
  await flushPromises()
  expect(view.find('.saved .review').exists()).toBe(false)
  expect(view.find('dialog').exists()).toBe(false)
  expect(store.live?.accountConfirmed).toBe(current.accountConfirmed)
  expect(store.live?.historyVisit).toBe(current.historyVisit)
  expect(store.saved).toBeNull()
  expect(store.detail).toBeNull()
})

it('lets a newer probe supersede a pending account check during replay selection', async () => {
  current = sample({ accountConfirmed: true, historyVisit: '1' })
  const store = useCombatStore()
  await store.refresh()
  const old = Promise.withResolvers<ReturnType<typeof sample>>()
  vi.spyOn(api, 'current').mockReturnValueOnce(old.promise)
  const earlier = store.refresh()
  await store.refresh()
  await store.review(record)
  old.resolve(sample({ accountConfirmed: false }))
  await earlier
  expect(store.saved?.id).toBe(record.id)
  const fresh = Promise.withResolvers<ReturnType<typeof sample>>()
  vi.spyOn(api, 'current').mockReturnValueOnce(fresh.promise)
  const later = store.refresh()
  await store.review(record)
  current = sample({ accountConfirmed: false })
  fresh.resolve(current)
  await later
  expect(store.live?.accountConfirmed).toBe(false)
  expect(store.saved).toBeNull()
})
