import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { nextTick, ref } from 'vue'
import { afterEach, expect, it, vi } from 'vitest'
import { connected, invoke } from '../../remote'
import { useCoreStore } from '../../stores/core'
import GuildView from '../GuildView.vue'

vi.mock('../../remote', () => ({ remote: true, connected: ref(true), invoke: vi.fn() }))
enableAutoUnmount(afterEach)
afterEach(() => {
  vi.restoreAllMocks()
  vi.mocked(invoke).mockReset()
})

const toggle = '[aria-controls=guild-history]'
const accounts = [{ region: 1, alias: 5 }, { region: 1, alias: 7 }, { region: 2, alias: 8 }]
const page = (ms: number, before: string | null = null) => ({ rows: [{ ms, text: String(ms) }], before })

function setup(locale: string) {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue(locale)
  setActivePinia(createPinia())
  connected.value = true
  return mount(GuildView, { global: { stubs: { RouterLink: true, RemoteDevices: true } } })
}

it.each([
  ['zh-TW', '帳號'], ['ja', 'アカウント'], ['en', 'Account'],
])('queries shared chat without a current player in %s and retains filters across snapshots', async (locale, label) => {
  const view = setup(locale!)
  const core = useCoreStore()
  vi.mocked(invoke).mockResolvedValueOnce(accounts).mockResolvedValueOnce(page(1))
    .mockResolvedValueOnce(page(2, '17')).mockResolvedValueOnce(page(3))
  expect(view.find(toggle).exists()).toBe(true)
  await view.get(toggle).trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenNthCalledWith(1, 'guild_accounts')
  expect(view.findAll('option').map(o => o.text())).toEqual([
    'TW · ' + label + ' 5', 'TW · ' + label + ' 7', 'JP · ' + label + ' 8',
  ])
  expect(view.findAll('li')).toHaveLength(1)
  await view.get('input[type=date]').setValue('2026-01-02')
  await view.get('input[type=search]').setValue(' tea[1] ')
  await view.get('form').trigger('submit')
  await flushPromises()
  core.combatFacts.acceptSourceStarted(2n, 4n)
  core.character.reset()
  await nextTick()
  await view.get('ol + button').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('guild_page', { request: {
    region: 1, alias: 5, start: new Date(2026, 0, 2).getTime(), end: new Date(2026, 0, 3).getTime(),
    search: 'tea[1]', before: '17',
  } })
  expect(view.findAll('li')).toHaveLength(2)
  await view.get(toggle).trigger('click')
  expect(view.find('form').exists()).toBe(false)
  expect(view.findAll('li')).toHaveLength(0)
})

it('rejects delayed replies after changing accounts, regions and losing the share', async () => {
  const view = setup('en')
  let finish!: (value: unknown) => void
  let older!: (value: unknown) => void
  vi.mocked(invoke).mockResolvedValueOnce(accounts).mockResolvedValueOnce(page(1))
    .mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
    .mockResolvedValueOnce(page(2, '15'))
    .mockReturnValueOnce(new Promise(resolve => { older = resolve }))
  await view.get(toggle).trigger('click')
  await flushPromises()
  await view.get('select').setValue('7')
  expect(view.findAll('li')).toHaveLength(0)
  await view.get('select').setValue('8')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('guild_page', { request: { region: 2, alias: 8, search: '' } })
  finish(page(3))
  await flushPromises()
  expect(view.findAll('li')).toHaveLength(1)
  expect(view.get('bdi').text()).toBe('2')
  await view.get('ol + button').trigger('click')
  connected.value = false
  older(page(4))
  await flushPromises()
  expect(view.findAll('li')).toHaveLength(0)
  expect(view.find('select').exists()).toBe(false)
  expect(view.find(toggle).exists()).toBe(false)
})

it('does not reopen a superseded list when leaving history and retrying an empty archive', async () => {
  const view = setup('en')
  let list!: (value: unknown) => void
  vi.mocked(invoke).mockReturnValueOnce(new Promise(resolve => { list = resolve })).mockResolvedValueOnce([])
  await view.get(toggle).trigger('click')
  await view.get(toggle).trigger('click')
  await view.get(toggle).trigger('click')
  await flushPromises()
  list(accounts)
  await flushPromises()
  expect(view.find('select').exists()).toBe(false)
  expect(view.get('[role=status]').text()).toMatch(/no saved/i)
  expect(invoke).toHaveBeenCalledTimes(2)
})
