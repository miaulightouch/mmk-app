import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { nextTick } from 'vue'
import { RouterView } from 'vue-router'
import { afterEach, expect, it, vi } from 'vitest'
import router from '../../router'
import { EntityAction, EntityKind, FactSchema, Region } from '../../proto/gen/mmk_pb'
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
  character.ended = true
  await router.push('/character')
  await nextTick()
  expect(view.text()).toContain(ended)
  expect(view.text()).toContain(solo)
  expect(view.text()).toContain('X 0')
  expect(view.text()).toContain('Y -2.5')
  expect(view.get('time').attributes('datetime')).toBe('1970-01-01T00:00:00.000Z')
  expect(view.html()).not.toMatch(/private-key|891234567|923456789/)
  view.unmount()
})
