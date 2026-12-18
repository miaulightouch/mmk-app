import { create } from '@bufbuild/protobuf'
import { invoke } from '@tauri-apps/api/core'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { nextTick } from 'vue'
import { afterEach, expect, it, vi } from 'vitest'
import { CaptureState, EntityAction, EntityKind, FactSchema, Region } from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../../stores/core'
import GuildView from '../GuildView.vue'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn<typeof invoke>() }))
enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

function setup(locale: string) {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue(locale)
  setActivePinia(createPinia())
  const core = useCoreStore()
  core.mode = 'live'
  core.combatFacts.acceptSourceStarted(2n, 4n)
  const entity = (accountId?: string, sourceZone = 3n) => core.character.apply(create(FactSchema, {
    sourceGeneration: 4n, region: Region.TW, sourceZone, accountId, body: { case: 'entity', value: {
      instanceId: 1n, characterId: 'actor', kind: EntityKind.PLAYER, action: EntityAction.UPSERT, isLocal: true,
    } },
  }))
  const zone = (sourceZone: bigint) => core.character.apply(create(FactSchema, {
    sourceGeneration: 4n, region: Region.TW, sourceZone,
    body: { case: 'zone', value: { zoneGeneration: sourceZone, zoneId: 4n } },
  }))
  zone(3n)
  entity()
  const view = mount(GuildView, { global: { stubs: { RouterLink: true } } })
  return { view, core, entity, zone }
}

it.each(['zh-TW', 'ja', 'en'])('shows only authorized history and searches by local date and word in %s', async locale => {
  const { view, core, entity } = setup(locale)
  const history = '[aria-controls="guild-history"]'
  expect(view.find(history).exists()).toBe(false)
  entity('first')
  await nextTick()
  expect(view.find(history).exists()).toBe(true)
  const midnight = new Date(2026, 0, 2).getTime()
  const item = { ms: midnight, text: '<b>Tea[1]' }
  vi.mocked(invoke).mockResolvedValueOnce({ rows: [item, item], before: '8' })
  await view.get(history).trigger('click')
  await flushPromises()
  expect(view.findAll('li')).toHaveLength(2)
  expect(view.find('li bdi b').exists()).toBe(false)
  await view.get('input[type=date]').setValue('2026-01-02')
  await view.get('input[type=search]').setValue(' tea[1] ')
  vi.mocked(invoke).mockResolvedValueOnce({ rows: [item] })
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('guild_history', { request: {
    source: { process: '2', source: '4' }, visit: '3',
    start: midnight, end: new Date(2026, 0, 3).getTime(), search: 'tea[1]',
  } })
  expect(view.findAll('li')).toHaveLength(1)
  entity()
  await nextTick()
  expect(view.findAll('li')).toHaveLength(0)
  expect(view.find(history).exists()).toBe(false)
  core.mode = 'recording'
  entity('first')
  await nextTick()
  expect(view.find(history).exists()).toBe(false)
})

it.each(['zone', 'source', 'ended', 'account', 'invalidate'])('discards late guild replies after %s', async change => {
  const { view, core, entity, zone } = setup('en')
  entity('first')
  await nextTick()
  let finish!: (rows: unknown) => void
  vi.mocked(invoke).mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
  await view.get('[aria-controls="guild-history"]').trigger('click')
  if (change === 'source') core.combatFacts.acceptSourceStarted(2n, 5n)
  if (change === 'ended') core.character.ended = true
  if (change === 'invalidate') core.character.invalidate()
  if (change === 'zone') zone(4n)
  if (change === 'account') entity('second')
  finish({ rows: [{ ms: 1000, text: 'late' }] })
  await flushPromises()
  expect(view.findAll('li')).toHaveLength(0)
  expect(view.find('form').exists()).toBe(false)
})

it('appends earlier pages and discards private errors and previous results on failure', async () => {
  const { view, entity } = setup('en')
  entity('first')
  await nextTick()
  const row = { ms: 1000, text: 'example' }
  vi.mocked(invoke).mockResolvedValueOnce({ rows: [row], before: '123' })
    .mockResolvedValueOnce({ rows: [row] })
    .mockRejectedValueOnce(new Error('private-error'))
  await view.get('[aria-controls="guild-history"]').trigger('click')
  await flushPromises()
  await view.get('ol + button').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('guild_history', { request: expect.objectContaining({ before: '123' }) })
  expect(view.findAll('li')).toHaveLength(2)
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.findAll('li')).toHaveLength(0)
  expect(view.html()).not.toContain('private-error')
  expect(view.get('[role=status]').text()).toContain('Could not read')
})

it('closes guild history on a capture error and rejects a delayed page while retaining this session', async () => {
  const { view, core, entity } = setup('en')
  const status = {
    state: CaptureState.RUNNING, error: '', packets: 1, latency_ms: 1, pcap_dropped: 0,
    connections: 1, frames: 1, gaps: 0, resyncs: 0, messages: 1, unreadable: 0, unknown_opcodes: 0,
    facts: 1, facts_dropped: 0, pending_dropped: 0, bytes_out: 0, decode_latency: null, output_latency: null,
  }
  core.state = {
    kind: 'Running', process_generation: '2', contract_major: 1, core_version: '1', dev_build: false,
    pongs: 1, pong_age_ms: null, rtt_ms: null, status, app_dropped: 0, interrupted: false,
    live_error: null, resend_error: null,
  }
  entity('first')
  core.character.guildLines = [{ ms: 1000n, text: 'current' }]
  await nextTick()
  const history = '[aria-controls="guild-history"]'
  let finish!: (rows: unknown) => void
  vi.mocked(invoke).mockResolvedValueOnce({ rows: [{ ms: 1000, text: 'saved' }], before: '99' })
    .mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
  await view.get(history).trigger('click')
  await flushPromises()
  expect(view.get('bdi').text()).toBe('saved')
  await view.get('ol + button').trigger('click')
  core.state = { ...core.state, pongs: 2, status: { ...status, state: CaptureState.ERROR } }
  await nextTick()
  expect(view.find(history).exists()).toBe(false)
  expect(view.get('bdi').text()).toBe('current')
  expect(view.find('ol + button').exists()).toBe(false)
  finish({ rows: [{ ms: 1000, text: 'late' }], before: '42' })
  await flushPromises()
  expect(view.findAll('li')).toHaveLength(1)
  expect(view.get('bdi').text()).toBe('current')
  expect(view.find('ol + button').exists()).toBe(false)
})
