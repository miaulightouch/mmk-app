import { enableAutoUnmount, flushPromises, mount, RouterLinkStub } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import * as content from '../../core/content'
import { useCoreStore } from '../../stores/core'
import { create } from '@bufbuild/protobuf'
import { ContentReplySchema, ContentStatus, NameKind } from '../../proto/gen/mmk_pb'
import { combatClient } from '../client'
import { useCombatStore } from '../../stores/combat'
import HomeView from '../../views/HomeView.vue'
import { at, first, syntheticFight } from './fixture'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

async function open(onlySecondInRange = false) {
  setActivePinia(createPinia())
  const store = useCombatStore()
  store.locale = 'zh-TW'
  const { snapshot } = syntheticFight()
  const [a, b] = snapshot.stats!.skills
  Object.assign(a!, { playerName: '青', enhancementLevel: 0, strong: .25, followUp: .1, damage: '9007199254740993', estimatedDamage: '200' })
  b!.playerName = '橙'
  vi.spyOn(combatClient, 'current').mockResolvedValue(snapshot)
  vi.spyOn(combatClient, 'query').mockImplementation(async q => ({
    ...snapshot, encounter: q.encounter, range: q.range ?? null,
    stats: { ...snapshot.stats!,
      players: q.range && onlySecondInRange ? snapshot.stats!.players.slice(1) : snapshot.stats!.players,
      skills: snapshot.stats!.skills.map(row => q.range
      ? { ...row, enhancementLevel: undefined, damage: '30', strong: 0, estimatedDamage: null } : { ...row }) },
  }))
  const view = mount(HomeView, { global: { stubs: { RouterLink: RouterLinkStub } } })
  await flushPromises()
  return { view, snapshot, store }
}

it('lists unknown owners separately, expands each companion and uses only its party hits', async () => {
  const { view, snapshot, store } = await open()
  const stats = snapshot.stats!
  const base = stats.players[0]!
  stats.ranking = [base]
  stats.companions = [
    { ...base, instanceId: '7', damage: '12', ownerInstanceId: '1', party: { ...base, damage: '9' } },
    { ...base, instanceId: '8', damage: '4', ownerInstanceId: '1', party: null },
    { ...base, instanceId: '9', damage: '5', ownerInstanceId: null, party: null },
  ]
  snapshot.version = '2'
  snapshot.latestEncounter = { ...snapshot.latestEncounter!, version: '2' }
  await store.refresh()
  const children = '.ranking [data-companion]'
  const button = '.ranking [data-player="1"] .pet-toggle'
  expect(view.findAll(children)).toHaveLength(1)
  expect(view.get(children).text()).toContain('主人未知')
  await view.get(button).trigger('click')
  expect(view.findAll(children)).toHaveLength(3)
  expect(view.get('[data-companion="7"]').text()).toContain('傷害 12')
  expect(view.get('[data-player="1"]').attributes('data-damage')).toBe('60')
  await view.get('[data-testid="party-only"]').trigger('click')
  expect(view.findAll(children)).toHaveLength(1)
  expect(view.get(children).text()).toContain('傷害 9')
  expect(view.get('.attribution').text()).toContain('含同伴傷害 9')
  await view.get(button).trigger('click')
  expect(view.findAll(children)).toHaveLength(0)
})

const firstButton = '.skills [data-player="1"] button'
const secondButton = '.skills [data-player="2"] button'
const detail = '.skills .skill-detail'

it('labels confirmed skill enhancement including zero and clears it on a new range', async () => {
  const { view, store } = await open()
  expect(view.get(secondButton).text()).not.toContain('+0')
  await view.get('.ranking [data-player="1"] .name').trigger('click')
  await view.get(firstButton).trigger('click')
  for (const [locale, label] of [['zh-TW', '技能強化'], ['ja', 'スキル強化'], ['en', 'Skill upgrade']] as const) {
    store.locale = locale
    await flushPromises()
    expect(view.get(firstButton).text()).toContain('+0')
    expect(view.get(firstButton).attributes('aria-label')).toContain(label + ' +0')
    expect(view.get(detail).text()).toContain(label + ' +0')
  }
  await store.select({ startNs: at(0), endNs: at(1) })
  expect(view.get(firstButton).text()).not.toContain('+0')
  expect(view.get(detail).text()).not.toContain('Skill upgrade')
})

it('discloses one owner and exact damage with independently known rates', async () => {
  const { view } = await open()
  expect(view.get('.skills [data-player="1"]').text()).toContain('10.0%')
  await view.get(firstButton).trigger('click')
  expect(view.get(firstButton).attributes('aria-expanded')).toBe('true')
  const text = view.get(detail).text()
  expect(text).toContain('青')
  expect(text).toContain('傷害 9,007,199,254,740,993')
  expect(text).toContain('其中估計 200')
  expect(text).toContain('強擊率 25.0%')
  await view.get(secondButton).trigger('click')
  expect(view.get(firstButton).attributes('aria-expanded')).toBe('false')
  expect(view.findAll(detail)).toHaveLength(1)
  expect(view.get(detail).text()).toContain('橙')
  expect(view.get(detail).text()).toContain('強擊率 —')
  expect(view.get(detail).text()).not.toContain('其中估計')
  await view.get(secondButton).trigger('click')
  expect(view.find(detail).exists()).toBe(false)
})

it('refreshes the expanded skill across ranges, playback and reordered revisions', async () => {
  const { view, snapshot, store } = await open()
  await view.get(firstButton).trigger('click')
  await store.select({ startNs: at(0), endNs: at(1) })
  expect(view.get(detail).text()).toContain('強擊率 0.0%')
  expect(view.get(detail).text()).not.toContain('其中估計')
  await store.select(null)
  expect(view.get(detail).text()).toContain('強擊率 25.0%')
  await store.seek(first + 1n)
  expect(view.get(detail).text()).toContain('傷害 30')
  await store.latest()
  snapshot.version = '2'
  snapshot.latestEncounter = { ...snapshot.latestEncounter!, version: '2' }
  snapshot.stats!.skills[0]!.damage = '5'
  snapshot.stats!.skills[0]!.estimatedDamage = '0'
  snapshot.stats!.skills.reverse()
  await store.refresh()
  expect(view.get(firstButton).attributes('aria-expanded')).toBe('true')
  expect(view.get(detail).text()).toContain('傷害 5')
  expect(view.get(detail).text()).toContain('其中估計 0')
})

it('forgets the expansion when filtered away or replaced at a timestamp tie', async () => {
  const { view, snapshot, store } = await open()
  await view.get(firstButton).trigger('click')
  await view.get('.ranking [data-player="2"] .name').trigger('click')
  await view.get('.skills .reset').trigger('click')
  expect(view.find(detail).exists()).toBe(false)
  await view.get(firstButton).trigger('click')
  snapshot.version = '2'
  snapshot.latestEncounter = { ...snapshot.latestEncounter!, version: '2', firstIngestOrder: '5' }
  await store.refresh()
  expect(view.find(detail).exists()).toBe(false)
})

it('collapses when leaving the live table between locales', async () => {
  const { view, store } = await open()
  for (const [locale, label] of [['zh-TW', '強擊率'], ['ja', '強撃率'], ['en', 'Strong hit rate']] as const) {
    store.locale = locale
    expect(view.get(firstButton).attributes('aria-expanded')).toBe('false')
    await view.get(firstButton).trigger('click')
    expect(view.get(detail).text()).toContain(label)
    await view.setProps({ analysis: true })
    await view.setProps({ analysis: false })
  }
})

it('shows only observed changes related to the chosen player and selection', async () => {
  const lookup = vi.spyOn(content, 'queryContent').mockImplementation(async ({ body }) => {
    if (body.case !== 'names') throw new Error()
    return create(ContentReplySchema, { status: ContentStatus.OK, body: { case: 'names', value: {
      items: body.value.keys.map(({ key }) => key === '72' ? { status: ContentStatus.MISSING } :
        { status: ContentStatus.OK, text: '效果' + key }),
    } } })
  })
  const { view, store, snapshot } = await open(true)
  useCoreStore().combatFacts.acceptSourceStarted(1n, 1n)
  snapshot.stats!.players[1]!.playerName = '橙'
  const event = { kind: 'effect', instanceId: '10', targetInstanceId: '1', effectId: '70',
    casterInstanceId: '2', action: 1, stacks: 0, tsNs: at(0), ingestOrder: '4' } as const
  Object.assign(snapshot.rows[0]!, { targetInstanceId: '9' })
  snapshot.rows.push(
    event,
    { ...event, action: 2, stacks: 2, ingestOrder: '5' },
    { ...event, action: 3, stacks: null, ingestOrder: '6', tsNs: at(1) },
    { ...event, targetInstanceId: '9', effectId: '71', casterInstanceId: null, instanceId: '11', ingestOrder: '7', tsNs: at(1) },
    { ...event, targetInstanceId: '8', effectId: '72', casterInstanceId: '1', instanceId: '12', ingestOrder: '8', tsNs: at(1) },
    { ...event, targetInstanceId: '2', effectId: '73', casterInstanceId: null, instanceId: '13', ingestOrder: '9', tsNs: at(1) },
  )
  snapshot.version = '2'
  snapshot.latestEncounter = { ...snapshot.latestEncounter!, version: '2' }
  await store.refresh()
  await view.get('.ranking [data-player="1"] .name').trigger('click')
  await view.get('[data-testid="show-effects"]').trigger('click')
  const rows = () => view.findAll('.effects tbody tr').map(row => row.findAll('td').map(cell => cell.text()))
  await flushPromises()
  const batch = lookup.mock.calls[0]?.[0].body
  expect(batch?.case === 'names' && batch.value.keys.map(k => [k.kind, k.key])).toEqual(
    ['70', '71', '72'].map(key => [NameKind.EFFECT, key]))
  expect(rows().map(row => row.slice(1))).toEqual([
    ['效果70 #70', '附加', '0', '#1', '#2 橙'],
    ['效果70 #70', '更新', '0 → 2', '#1', '#2 橙'],
    ['效果70 #70', '結束', '—', '#1', '#2 橙'],
    ['效果71 #71', '附加', '0', 'ID 9', '—'],
    ['缺少名稱 #72', '附加', '0', 'ID 8', '#1'],
  ])
  await store.select({ startNs: at(1), endNs: at(2) })
  expect(view.find('.ranking [data-player="1"]').exists()).toBe(false)
  expect(rows().map(row => row[1])).toEqual(['效果70 #70', '缺少名稱 #72'])
  await view.get('.ranking [data-player="2"] .name').trigger('click')
  await flushPromises()
  expect(rows().map(row => row[1])).toEqual(['效果70 #70', '效果73 #73'])
  expect(lookup).toHaveBeenCalledTimes(2)
  await view.get('.effects .reset').trigger('click')
  expect(view.find('.effects').exists()).toBe(false)
  expect(view.find(firstButton).exists()).toBe(true)
})

it('keeps a player on the effects panel for a hitless range and releases the filter on return', async () => {
  const { view, store, snapshot } = await open(true)
  snapshot.rows.push({ kind: 'effect', instanceId: '10', targetInstanceId: '1', effectId: null,
    casterInstanceId: null, action: 3, stacks: null, tsNs: at(1), ingestOrder: '4' })
  snapshot.version = '2'
  snapshot.latestEncounter = { ...snapshot.latestEncounter!, version: '2' }
  await store.refresh()
  await view.setProps({ analysis: true })
  await view.get('.ranking [data-player="1"] .name').trigger('click')
  await view.get('.casting [data-testid="show-effects"]').trigger('click')
  await store.select({ startNs: at(1), endNs: at(2) })
  expect(view.findAll('.effects tbody tr')).toHaveLength(1)
  expect(view.get('.effects tbody tr').findAll('td').slice(1).map(cell => cell.text())).toEqual(['—', '結束', '—', '#1', '—'])
  await view.get('.effects .ml-auto').trigger('click')
  expect(view.find('.effects').exists()).toBe(false)
  expect(view.get('.casting').text()).not.toContain('重設')
})
