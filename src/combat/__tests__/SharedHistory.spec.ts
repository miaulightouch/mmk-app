import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { connected, invoke } from '../../remote'
import { useCombatStore } from '../../stores/combat'
import { useCoreStore } from '../../stores/core'
import HistoryMenu from '../HistoryMenu.vue'
import { at, sample, syntheticFight } from './fixture'
import type { Query } from '../client'

vi.mock('../../remote', () => ({ remote: true, invoke: vi.fn(), connected: ref(true) }))

it('opens a remote archive without a session and keeps it through live polls until disconnect', async () => {
  setActivePinia(createPinia())
  const combat = useCombatStore()
  const { snapshot, hits } = syntheticFight()
  const first = { id: '10', region: 1, alias: 1, version: '1', savedNs: at(0),
    firstNs: at(0), endNs: at(2), throughNs: at(2), complete: true, damage: '100', dps: 50 }
  const entries = [first, { ...first, id: '11' }, { ...first, id: '12', alias: 2 },
    { ...first, id: '13', region: 2, alias: 3 }]
  let current: ReturnType<typeof sample> | null = null
  let release: () => void = () => {}
  const pending = new Promise<void>(resolve => { release = resolve })
  vi.mocked(invoke).mockImplementation(async <T>(command: string, args?: Record<string, unknown>) => {
    if (command === 'history_list') return entries as T
    if (command === 'combat_current') return current as T
    if (command === 'combat_hit') {
      await pending
      return { target: args?.target, version: '1', current: hits[0], revisions: hits.slice(0, 1) } as T
    }
    if (command !== 'combat_query') throw Error(command)
    const q = args?.request as Query
    const { target } = q
    if (!('shared' in target)) return current as T
    const latestEncounter = { ...snapshot.latestEncounter!, target }
    return { ...snapshot, target, region: target.shared.region, latestEncounter,
      encounter: q.encounter, range: q.range ?? null, observedThroughNs: q.playheadNs ?? at(2) } as T
  })
  const view = mount(HistoryMenu)
  const open = async () => {
    await view.get('[aria-controls=recordings]').trigger('click')
    await flushPromises()
  }
  await open()
  expect(view.findAll('option')).toHaveLength(3)
  expect(view.findAll('.saved .review')).toHaveLength(2)
  expect(view.find('.more').exists()).toBe(false)
  await view.get('select').setValue('3')
  expect(view.get('.saved').text()).toContain('JP')
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  expect(combat.page?.target).toEqual({ shared: { saved: '13', region: 2, alias: 3 } })
  expect(combat.encounter?.region).toBe(2)
  current = sample({ accountConfirmed: false })
  await combat.refresh()
  useCoreStore().combatFacts.acceptSourceStarted(4n, 3n)
  await combat.refresh()
  expect(combat.saved?.id).toBe('13')
  await combat.seek(BigInt(at(1)))
  await combat.select({ startNs: at(0), endNs: at(1) })
  expect(combat.encounter?.range?.endNs).toBe(at(1))
  current = sample({ target: { session: { process: '4', source: '3' } }, region: 1, accountConfirmed: true })
  await combat.refresh()
  expect(combat.live?.region).toBe(1)
  vi.mocked(invoke).mockRejectedValueOnce('unavailable')
  await combat.refresh()
  expect(combat.live).toBeNull()
  expect(combat.failed).toBe(false)
  expect(combat.saved?.id).toBe('13')
  await combat.refresh()
  expect(combat.live?.region).toBe(1)
  expect(combat.page?.target).toEqual({ shared: { saved: '13', region: 2, alias: 3 } })
  expect(combat.selection).toEqual({ startNs: at(0), endNs: at(1) })
  expect(combat.encounter?.range?.endNs).toBe(at(1))
  expect(combat.position).toBe(BigInt(at(1)))
  const inspection = combat.inspectHit('1')
  await open()
  await view.get('select').setValue('2')
  await view.get('.saved .review').trigger('click')
  await flushPromises()
  release()
  await inspection
  expect(combat.detail).toBeNull()
  expect(combat.saved?.id).toBe('12')
  expect(combat.source?.region).toBe(1)
  combat.invalidateReview('stale')
  await flushPromises()
  vi.mocked(invoke).mockRejectedValueOnce('unavailable')
  await combat.refresh()
  await combat.refresh()
  expect(combat.reviewError).toBe('recordChanged')
  expect(combat.live?.region).toBe(1)
  expect(combat.page).toBeNull()
  await combat.review(entries[0])
  expect(combat.saved?.id).toBe('10')
  connected.value = false
  expect(combat.page).toBeNull()
  expect(combat.saved).toBeNull()
  view.unmount()
})
