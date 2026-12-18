import { create } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { nextTick } from 'vue'
import { defaults } from '../../settings/client'
import { useSettingsStore } from '../../stores/settings'
import { it, expect, beforeEach, vi, afterEach } from 'vitest'
import ProgressView from '../ProgressView.vue'
import { useCoreStore } from '../../stores/core'
import * as content from '../../core/content'
import { ContentReplySchema, ContentStatus, FactSchema, Region, PersonalProgressSchema } from '../../proto/gen/mmk_pb'

afterEach(() => vi.restoreAllMocks())

beforeEach(() => {
  setActivePinia(createPinia())
  useSettingsStore().committed = {
    values: { desktop: defaults, automatic: true, field: false, locale: 'zh-TW' },
    invalid: [], blocked: null,
  }
})

it('filters a snapshot by claim and key and resets filters on tab switch',async()=>{
  const progress=create(PersonalProgressSchema,{
    daily:[{key:21n,claimed:true},{key:22n,claimed:false}],
    shops:[{key:31n,count:3n}],
  })
  const wrapper=mount(ProgressView,{props:{progress}})
  expect(wrapper.findAll('tbody tr')).toHaveLength(2)
  await wrapper.get('input[type=checkbox]').setValue(true)
  expect(wrapper.get('tbody').text()).toContain('22')
  expect(wrapper.findAll('tbody tr')).toHaveLength(1)
  await wrapper.get('input[type=search]').setValue('21')
  expect(wrapper.find('tbody').exists()).toBe(false)
  await wrapper.findAll('button').find(b=>b.text().includes('商店'))!.trigger('click')
  expect(wrapper.get('tbody').text()).toContain('31')
})

it('counts down individual quests at source time and marks only the changed instance', async () => {
  const sourceMs = 1700000000000n
  const progress = create(PersonalProgressSchema, { questsReady: true, quests: [
    { key: 4n, questInstance: 1n, timeRaw: sourceMs + 62000n },
    { key: 4n, questInstance: 2n, timeRaw: sourceMs },
  ] })
  const view = mount(ProgressView, { props: { progress, sourceMs, updatedMissions: new Set(['quests/1']) } })
  await view.findAll('button').find(b => b.text().includes('日誌'))!.trigger('click')
  const rows = view.findAll('tbody tr')
  expect(rows[0]!.text()).toContain('1分 2秒')
  expect(rows[0]!.find('.updated').exists()).toBe(true)
  expect(rows[1]!.text()).toContain('期限已到')
  expect(rows[1]!.find('.updated').exists()).toBe(false)
  view.unmount()
})

it('anchors replay estimates to source time',async()=>{
 const sourceMs=1700000000000n
 const progress=create(PersonalProgressSchema,{work:[{key:4n,finishMs:sourceMs+62000n}]})
 const wrapper=mount(ProgressView,{props:{progress,sourceMs}})
 await wrapper.findAll('button').find(b=>b.text().includes('加工'))!.trigger('click')
 expect(wrapper.get('tbody').text()).toContain('1分 2秒')
 const settings = useSettingsStore()
 const filter = wrapper.get<HTMLInputElement>('input[type=search]')
 await filter.setValue('4')
 for (const [locale, label, duration] of [['ja', '番号で絞り込み', '1分 2秒'], ['en', 'Filter by code', '1m 2s']] as const) {
   settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
   await nextTick()
   expect(filter.attributes('aria-label')).toBe(label)
   expect(filter.element.value).toBe('4')
   expect(wrapper.get('tbody').text()).toContain(duration)
   expect(wrapper.get('tbody').text()).toContain(new Date(Number(sourceMs + 62000n)).toLocaleString(locale, {
     year:'numeric', month:'2-digit', day:'2-digit', hour:'2-digit', minute:'2-digit', hour12:false,
   }))
 }
 wrapper.unmount()
})

it('shows mission names, current and goal, and excludes only verified members-only rows', async () => {
  const core = useCoreStore()
  core.combatFacts.acceptProcess(1n)
  core.combatFacts.acceptSourceStarted(1n, 1n)
  core.character.apply(create(FactSchema, {
    region: Region.TW, sourceGeneration: 1n, body: { case: 'zone', value: { zoneGeneration: 1n } },
  }))
  const progress = create(PersonalProgressSchema, {
    daily: [{ key: -1n, count: 2n }, { key: 22n, count: 0n }],
    weekly: [{ key: 31n, count: 8n, claimed: true }],
  })
  const mission = (key: string, title: string, objective: string, goal: number, membersOnly: boolean) =>
    ({ body: { case: 'dailyMission' as const, value: { key, title, objective, goal, membersOnly } } })
  vi.spyOn(content, 'queryContent').mockResolvedValueOnce(create(ContentReplySchema, {
    status: ContentStatus.OK, body: { case: 'page', value: { items: [
      mission('4294967295', '討伐', '擊退魔物', 3, true), mission('31', '採集', '採集木材', 7, false),
    ] } },
  })).mockResolvedValue(create(ContentReplySchema, { status: ContentStatus.UNREADABLE }))
  const view = mount(ProgressView, { props: { progress } })
  await flushPromises()
  expect(view.get('tbody').text()).toContain('討伐')
  expect(view.get('tbody').text()).toContain('擊退魔物')
  expect(view.get('tbody').text()).toContain('2 / 3')
  expect(view.get('tbody').text()).toContain('會員限定')
  await view.get('input[type=search]').setValue('魔物')
  expect(view.findAll('tbody tr')).toHaveLength(1)
  await view.get('input[type=search]').setValue('')
  await view.findAll('label').find(x => x.text().includes('排除會員限定'))!.get('input').setValue(true)
  expect(view.findAll('tbody tr')).toHaveLength(1)
  expect(view.get('tbody').text()).toContain('22')
  await view.findAll('button').find(x => x.text().includes('每週'))!.trigger('click')
  expect(view.get('tbody').text()).toContain('採集')
  expect(view.get('tbody').text()).toContain('8 / 7')
  core.combatFacts.acceptSourceStarted(1n, 2n)
  await flushPromises()
  expect(view.get('tbody').text()).not.toContain('採集')
  expect(view.get('tbody').text()).toContain('31')
  view.unmount()
})

it('joins visible shop products by unsigned key and keeps historical counts separate from limits', async () => {
  const core = useCoreStore()
  core.combatFacts.acceptProcess(1n)
  core.combatFacts.acceptSourceStarted(1n, 1n)
  core.character.apply(create(FactSchema, {
    region: Region.TW, sourceGeneration: 1n, body: { case: 'zone', value: { zoneGeneration: 1n } },
  }))
  const progress = create(PersonalProgressSchema, {
    shops: [{ key: -1n, count: 2n, timeRaw: 1700000000000n }, { key: 123n, count: 0n }],
  })
  const shop = create(ContentReplySchema, {
    status: ContentStatus.OK, body: { case: 'page', value: { items: [
      { body: { case: 'shopProduct', value: {
        key: '4294967295', rewardName: '煎蛋', rewardParameter: 'TestEgg', rewardKind: 'Consumable',
        limitScope: 'Account', purchaseLimit: 8, restockCycle: 'Daily',
      } } },
    ] } },
  })
  const missing = create(ContentReplySchema, { status: ContentStatus.UNREADABLE })
  vi.spyOn(content, 'queryContent').mockResolvedValueOnce(missing).mockResolvedValueOnce(shop).mockResolvedValue(missing)
  const view = mount(ProgressView, { props: { progress } })
  await view.findAll('button').find(b => b.text().includes('商店'))!.trigger('click')
  await flushPromises()
  const cells = view.findAll('tbody tr')[0]!.findAll('td').map(c => c.text())
  expect(cells[0]).toContain('TestEgg')
  expect(cells[0]).toContain('煎蛋')
  expect(cells.slice(1, 4)).toEqual(['2', '帳號 8', '每日'])
  expect(cells[4]).toContain('2023')
  expect(view.findAll('tbody tr')[1]!.text()).toContain('123')
  expect(view.text()).toContain('無法推算')
  await view.get('input[type=search]').setValue('煎蛋')
  expect(view.findAll('tbody tr')).toHaveLength(1)
  await view.get('input[type=search]').setValue('egg')
  expect(view.findAll('tbody tr')).toHaveLength(1)
  const settings = useSettingsStore()
  for (const [locale, label] of [['ja', 'アカウント 8'], ['en', 'Account 8']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    expect(view.get('tbody').text()).toContain(label)
  }
  await view.get('input[type=search]').setValue('')
  core.combatFacts.acceptSourceStarted(1n, 2n)
  await flushPromises()
  expect(view.text()).not.toContain('TestEgg')
  expect(view.text()).not.toContain('煎蛋')
  expect(view.get('tbody').text()).toContain('-1')
  view.unmount()
})

it('searches the static job board separately from personal counts and keeps the known weekly reset', async () => {
  const core = useCoreStore()
  core.combatFacts.acceptProcess(1n)
  core.combatFacts.acceptSourceStarted(1n, 1n)
  core.character.apply(create(FactSchema, {
    region: Region.TW, sourceGeneration: 1n, body: { case: 'zone', value: { zoneGeneration: 1n } },
  }))
  const progress = create(PersonalProgressSchema, { jobReset: 1700000000000n })
  const jobs = create(ContentReplySchema, {
    status: ContentStatus.OK, body: { case: 'page', value: { items: [
      { body: { case: 'partTimeJob', value: { key: 'Test_A', category: 'DayOfWeek', difficulty: 'Easy', objective: '採集' } } },
      { body: { case: 'partTimeJob', value: { key: 'Test_B', category: 'Special', difficulty: 'Hard', objective: '採集' } } },
    ] } },
  })
  vi.spyOn(content, 'queryContent').mockResolvedValueOnce(create(ContentReplySchema))
    .mockResolvedValueOnce(jobs).mockResolvedValue(create(ContentReplySchema))
  const view = mount(ProgressView, { props: { progress } })
  await view.get('button[data-jobs]').trigger('click')
  await flushPromises()
  expect(view.text()).toMatch(/兼職每週重置.*2023/)
  expect(view.find('input[type=checkbox]').exists()).toBe(false)
  const filter = view.get('input[type=search]')
  for (const [term, count] of [['採集', 2], ['簡單', 1], ['特殊', 1], ['test_b', 1], ['Test_C', 0]] as const) {
    await filter.setValue(term)
    expect(view.findAll('tbody tr')).toHaveLength(count)
  }
  await filter.setValue('')
  const settings = useSettingsStore()
  for (const [locale, category, difficulty] of [['ja', '曜日別', '簡単'], ['en', 'Day of week', 'Easy']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    const text = view.get('tbody').text()
    for (const label of [category, difficulty, 'Test_A', '採集']) expect(text).toContain(label)
  }
  core.combatFacts.acceptSourceStarted(1n, 2n)
  await flushPromises()
  expect(view.text()).not.toContain('Test_A')
  expect(view.text()).toContain('Retry')
  view.unmount()
})
