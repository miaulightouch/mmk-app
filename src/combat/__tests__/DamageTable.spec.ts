import { enableAutoUnmount, flushPromises, mount, RouterLinkStub } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { combatClient } from '../client'
import { useCombatStore } from '../../stores/combat'
import HomeView from '../../views/HomeView.vue'
import { at, first, syntheticFight } from './fixture'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

async function open() {
  setActivePinia(createPinia())
  const store = useCombatStore()
  store.locale = 'zh-TW'
  const { snapshot } = syntheticFight()
  const [a, b] = snapshot.stats!.skills
  Object.assign(a!, { playerName: '青', strong: .25, followUp: .1, damage: '9007199254740993', estimatedDamage: '200' })
  b!.playerName = '橙'
  vi.spyOn(combatClient, 'current').mockResolvedValue(snapshot)
  vi.spyOn(combatClient, 'query').mockImplementation(async q => ({
    ...snapshot, encounter: q.encounter, range: q.range ?? null,
    stats: { ...snapshot.stats!, skills: snapshot.stats!.skills.map(row => q.range
      ? { ...row, damage: '30', strong: 0, estimatedDamage: null } : { ...row }) },
  }))
  const view = mount(HomeView, { global: { stubs: { RouterLink: RouterLinkStub } } })
  await flushPromises()
  return { view, snapshot, store }
}

const firstButton = '.skills [data-player="1"] button'
const secondButton = '.skills [data-player="2"] button'
const detail = '.skills .skill-detail'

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
