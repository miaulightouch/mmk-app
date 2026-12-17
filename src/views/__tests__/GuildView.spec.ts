import { create } from '@bufbuild/protobuf'
import { mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { nextTick } from 'vue'
import { RouterView } from 'vue-router'
import { afterEach, expect, it, vi } from 'vitest'
import { deserialize, serialize } from '../../remote'
import router from '../../router'
import { EntityAction, EntityKind, FactSchema, Region } from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../../stores/core'

afterEach(() => vi.restoreAllMocks())

it.each([
  ['zh-TW', '公會聊天'], ['ja', 'ギルドチャット'], ['en', 'Guild chat'],
])('filters only the current player’s latest chat by local capture date and literal text in %s', async (locale, title) => {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue(locale)
  const pinia = createPinia()
  await router.push('/')
  const view = mount(RouterView, { global: { plugins: [pinia, router] } })
  expect(view.find('nav a[href="/guild"]').exists()).toBe(true)
  await router.push('/character')
  expect(view.find('a[href="/guild"]').exists()).toBe(true)
  await router.push('/guild')
  expect(view.get('h1').text()).toContain(title)
  const { character } = useCoreStore(pinia)
  const actor = { instanceId: 1n, characterId: 'secret-key' }
  const entity = (accountId?: string) => character.apply(create(FactSchema, {
    region: Region.TW, accountId, body: { case: 'entity', value: {
      ...actor, kind: EntityKind.PLAYER, action: EntityAction.UPSERT, isLocal: true,
    } },
  }))
  const midnight = BigInt(new Date(2026, 0, 2).getTime())
  const line = (guildLine: string, sourceMs = midnight, accountId?: string) => character.apply(create(FactSchema, {
    region: Region.TW, accountId, body: { case: 'inventory', value: { ...actor, sourceMs, guildLine } },
  }))
  entity()
  line('expired')
  for (let n = 0; n < 97; n++) line('other', midnight - 2n)
  line('Tea[1]', midnight - 1n)
  line('Tea[2]')
  line('<img>TEA[1]')
  line('wrong account', midnight, 'private-account')
  await nextTick()
  const rows = () => view.findAll('li')
  expect(rows()).toHaveLength(100)
  expect(rows()[0]?.text()).toContain('<img>TEA[1]')
  expect(view.find('img').exists()).toBe(false)
  expect(view.html()).not.toMatch(/expired|secret-key|private-account|wrong account/)
  const search = view.get('input[type=search]')
  const day = view.get('select')
  await day.setValue('2026-01-02')
  expect(rows()).toHaveLength(2)
  await search.setValue(' tea[1] ')
  expect(rows()).toHaveLength(1)
  expect(router.currentRoute.value.fullPath).toBe('/guild')
  // Remote polling resets the viewer before restoring the desktop snapshot.
  const snapshot = serialize(character)
  character.reset()
  Object.assign(character, deserialize(snapshot))
  await nextTick()
  expect(rows()).toHaveLength(1)
  character.ended = true
  line('late tea[1]')
  await nextTick()
  expect(rows()).toHaveLength(1)
  await search.setValue('missing')
  expect(rows()).toHaveLength(0)
  await view.get('button').trigger('click')
  expect(rows()).toHaveLength(100)
  await search.setValue('needle')
  await day.setValue('2026-01-01')
  character.reset()
  entity()
  line('new source')
  await nextTick()
  expect(view.get('li').text()).toContain('new source')
  await view.get('input').setValue('new source')
  entity('another-account')
  line('next account', midnight, 'another-account')
  const changed = serialize(character)
  character.reset()
  Object.assign(character, deserialize(changed))
  await nextTick()
  expect(view.get('li').text()).toContain('next account')
  character.invalidate()
  await nextTick()
  expect(rows()).toHaveLength(0)
  view.unmount()
})
