import { create } from '@bufbuild/protobuf'
import { flushPromises } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { effectScope, ref } from 'vue'
import { afterEach, expect, it, vi } from 'vitest'
import * as content from '../../core/content'
import { ContentReplySchema, ContentStatus, Region } from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../../stores/core'
import { useCombatStore } from '../../stores/combat'
import { useEffectName } from '../useEffectName'
import type { SourceSummary } from '../client'
import { sample } from './fixture'

afterEach(() => vi.restoreAllMocks())

function setup(ids: (string | null)[]) {
  setActivePinia(createPinia())
  const { combatFacts } = useCoreStore()
  combatFacts.acceptSourceStarted(1n, 1n)
  const source = ref<SourceSummary>(sample())
  const visible = ref(ids)
  const scope = effectScope()
  const label = scope.run(() => useEffectName(() => source.value, () => visible.value))!
  return { combatFacts, source, visible, label, scope }
}

function reply(text: string[], revision = 1n) {
  return create(ContentReplySchema, {
    status: ContentStatus.OK, revision, body: { case: 'names', value: {
      items: text.map(text => ({ status: ContentStatus.OK, text })),
    } },
  })
}

it('isolates late replies across processes and never labels a saved fight from a live client', async () => {
  let late!: (result: ReturnType<typeof reply>) => void
  const lookup = vi.spyOn(content, 'queryContent')
    .mockImplementationOnce(() => new Promise(resolve => { late = resolve }))
    .mockResolvedValueOnce(reply(['回復']))
  const { combatFacts, source, label, scope } = setup(['1'])
  expect(label('1')).toBe('#1')
  combatFacts.acceptSourceStarted(2n, 1n)
  source.value = sample({ region: Region.JP, target: { session: { process: '2', source: '1' } } })
  await flushPromises()
  expect(lookup.mock.calls[1]?.[0].region).toBe(Region.JP)
  late(reply(['舊版']))
  await flushPromises()
  expect(label('1')).toBe('回復 #1')
  source.value = sample({ target: { saved: 'previous' } })
  await flushPromises()
  expect(label('1')).toBe('#1')
  expect(lookup).toHaveBeenCalledTimes(2)
  scope.stop()
})

it('batches unique visible keys and discards earlier pages when the catalog changes', async () => {
  const ids = Array.from({ length: 130 }, (_, i) => String(i + 1))
  const lookup = vi.spyOn(content, 'queryContent')
    .mockResolvedValueOnce(reply(ids.slice(0, 128).map(() => 'old')))
    .mockResolvedValueOnce(reply(['new', ' '], 2n))
    .mockResolvedValueOnce(reply(ids.slice(0, 128).map(id => 'effect' + id), 2n))
  const { label, visible, scope } = setup([...ids, null, ...ids])
  await flushPromises()
  expect(label('129')).toBe('new #129')
  expect(label('99')).toBe('effect99 #99')
  const store = useCombatStore()
  for (const [locale, missing] of [['zh-TW', '缺少名稱'], ['ja', '名称不明'], ['en', 'Name unavailable']] as const) {
    store.locale = locale
    expect(label('130')).toBe(missing + ' #130')
  }
  visible.value = ['99', '130']
  await flushPromises()
  expect(lookup).toHaveBeenCalledTimes(3)
  scope.stop()
})

it('clears old names on stale or changed error responses and retries the current selection', async () => {
  const lookup = vi.spyOn(content, 'queryContent')
    .mockResolvedValueOnce(reply(['old']))
    .mockResolvedValueOnce(create(ContentReplySchema, { status: ContentStatus.STALE, revision: 1n }))
    .mockResolvedValueOnce(reply(['new', 'added'], 2n))
    .mockResolvedValueOnce(create(ContentReplySchema, { status: ContentStatus.UNREADABLE, revision: 3n }))
    .mockResolvedValueOnce(reply(['current', 'other'], 3n))
  const { label, visible, scope } = setup(['1'])
  await flushPromises()
  expect(label('1')).toBe('old #1')
  visible.value = ['1', '2']
  await flushPromises()
  expect(label('1')).toBe('#1')
  await vi.waitFor(() => expect(label('2')).toBe('added #2'))
  expect(label('1')).toBe('new #1')
  visible.value = ['1', '2', '3']
  await flushPromises()
  expect(label('1')).toBe('current #1')
  expect(lookup).toHaveBeenCalledTimes(5)
  scope.stop()
})
