import { serialize, deserialize } from '../../remote'
import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { nextTick } from 'vue'
import { defaults } from '../../settings/client'
import { useSettingsStore } from '../../stores/settings'
import { it, expect, beforeEach, vi, afterEach } from 'vitest'
import ProgressView from '../ProgressView.vue'
import { useCoreStore } from '../../stores/core'
import * as content from '../../core/content'
import { ContentReplySchema, ContentStatus, FactSchema, EntityAction, EntityKind, Region, PersonalProgressSchema } from '../../proto/gen/mmk_pb'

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
    region: Region.TW, sourceGeneration: 1n, body: { case: 'zone', value: { zoneGeneration: 1n } }, tsNs: 1797804000000000000n,
  }))
  const progress = create(PersonalProgressSchema, {
    shops: [{ key: -1n, count: 2n, timeRaw: 1700000000000n }, { key: 123n, count: 0n }, { key: 321n, count: 2n }],
  })
  const shop = create(ContentReplySchema, {
    status: ContentStatus.OK, body: { case: 'page', value: { items: [
      { body: { case: 'shopProduct', value: {
        key: '4294967295', rewardName: '煎蛋', rewardParameter: 'TestEgg', rewardKind: 'Consumable',
        limitScope: 'Account', purchaseLimit: 8, restockCycle: 'Daily', restockUtcOffsetMinutes: 480,
      } } },
      { body: { case: 'shopProduct', value: { key: '321', restockCycle: 'None' } } },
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
  expect(cells.join(' ')).toContain('2026-12-22 06:00 UTC+8')
  expect(view.findAll('tbody tr')[1]!.text()).toContain('123')
  expect(view.text()).toContain('無法推算')
  const legacy = view.findAll('tbody tr')[2]!.text()
  expect(legacy).toContain('補貨時程未知')
  expect(legacy).not.toContain('無自動週期')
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

it('uses replay time, marks expired and incomplete cycles in three locales, and shares only confirmed rows', async () => {
  const { character } = useCoreStore()
  const reset = 1700000000000n
  const row = { key: 11n, count: 4n, claimed: true }
  const identity = { instanceId: 1n, characterId: 'self' }
  character.apply(create(FactSchema, { region: Region.TW, body: { case: 'entity', value: {
    ...identity, isLocal: true, action: EntityAction.UPSERT, kind: EntityKind.PLAYER,
  } } }))
  function send(sourceMs: bigint, progress: MessageInitShape<typeof PersonalProgressSchema>, missionUpdate = true) {
    character.apply(create(FactSchema, { region: Region.TW, tsNs: sourceMs * 1000000n, body: {
      case: 'inventory', value: { ...identity, sourceMs, missionUpdate, progress },
    } }))
  }
  send(reset - 1n, { dailyReset: reset, daily: [row], weekly: [row] }, false)
  const props = () => ({ progress: character.inventory!.progress!, sourceMs: character.sourceMs,
    updatedMissions: character.updatedMissions, cycles: character.missionCycles })
  const view = mount(ProgressView, { props: props() })
  const status = () => view.get('[data-mission-state]')
  expect(status().attributes('data-mission-state')).toBe('full')
  expect(view.get('tbody').text()).toContain('#11')
  await view.setProps({ sourceMs: reset })
  expect(status().attributes('data-mission-state')).toBe('expired')
  expect(view.find('tbody').exists()).toBe(false)
  expect(view.text()).not.toContain('沒有符合')
  expect(view.get('nav button').text()).toContain('—')
  await view.findAll('nav button')[1]!.trigger('click')
  expect(status().attributes('data-mission-state')).toBe('unknown')
  expect(view.get('tbody').text()).toContain('#11')
  await view.findAll('nav button')[0]!.trigger('click')
  send(reset + 1n, { dailyReset: reset + 86400000n })
  await view.setProps(props())
  expect(status().attributes('data-mission-state')).toBe('waiting')
  expect(view.text()).not.toContain('沒有符合')
  send(reset + 1n, { daily: [{ ...row, key: 21n }] })
  const shared = serialize(character)
  character.reset()
  Object.assign(character, deserialize(shared))
  await view.setProps(props())
  expect(status().attributes('data-mission-state')).toBe('partial')
  expect(view.get('tbody').text()).toContain('#21')
  expect(view.get('tbody').text()).not.toContain('#11')
  expect(view.find('.updated').exists()).toBe(true)
  const settings = useSettingsStore()
  for (const [locale, label] of [['zh-TW', '僅顯示'], ['ja', '受信'], ['en', 'received']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    expect(status().text()).toContain(label)
  }
  send(reset + 2n, { dailyReset: reset + 86400000n }, false)
  await view.setProps(props())
  expect(status().attributes('data-mission-state')).toBe('full')
  expect(view.text()).toContain('No matching records')
  view.unmount()
})

it('marks the weekly job reset expired at replay EOF in every locale and job tab', async () => {
  const reset = 1700000000000n
  const progress = create(PersonalProgressSchema, { jobReset: reset })
  const view = mount(ProgressView, { props: { progress, sourceMs: reset - 1n } })
  expect(view.text()).toMatch(/兼職每週重置.*2023/)
  expect(view.text()).not.toContain('期限已到')
  await view.setProps({ missionSourceMs: 0n })
  expect(view.text()).toMatch(/兼職每週重置.*未知/)
  await view.setProps({ missionSourceMs: reset })
  const settings = useSettingsStore()
  for (const [locale, label] of [['zh-TW', '期限已到'], ['ja', '期限切れ'], ['en', 'Expired']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    for (const tab of ['[data-jobs]', '[data-my-jobs]']) {
      await view.get(tab).trigger('click')
      expect(view.text()).toContain(label)
    }
  }
  await view.setProps({ progress: create(PersonalProgressSchema, { jobReset: reset + 604800000n }) })
  expect(view.text()).not.toContain('Expired')
  view.unmount()
})

it('expires live rows without further events, even if the wall clock then moves backwards', async () => {
  vi.useFakeTimers()
  const sourceMs = 1700000000000n
  vi.setSystemTime(Number(sourceMs))
  const progress = create(PersonalProgressSchema, { dailyReset: sourceMs + 1000n, jobReset: sourceMs + 1000n, daily: [{ key: 1n }] })
  let view = mount(ProgressView, { props: { progress, sourceMs, live: true } })
  try {
    expect(view.find('tbody').exists()).toBe(true)
    await vi.advanceTimersByTimeAsync(1000)
    expect(view.find('tbody').exists()).toBe(false)
    vi.setSystemTime(Number(sourceMs - 3000n))
    await vi.advanceTimersByTimeAsync(1000)
    expect(view.find('tbody').exists()).toBe(false)
    view.unmount()
    view = mount(ProgressView, { props: { progress, sourceMs, live: true } })
    expect(view.find('tbody').exists()).toBe(false)
    expect(view.get('[data-mission-state]').attributes('data-mission-state')).toBe('expired')
    expect(view.text()).toMatch(/兼職每週重置.*期限已到/)
    await view.setProps({ live: false })
    expect(view.find('tbody').exists()).toBe(true)
  } finally {
    view.unmount()
    vi.useRealTimers()
  }
})

it('retains live expiry across same-player updates and remote refresh, but clears it on player loss', async () => {
  vi.useFakeTimers()
  const { character } = useCoreStore()
  const sourceMs = 1700000000000n
  const player = { characterId: 'self', instanceId: 1n }
  const entity = (action: EntityAction) => character.apply(create(FactSchema, {
    region: Region.TW, body: { case: 'entity', value: { ...player, action, kind: EntityKind.PLAYER, isLocal: true } },
  }))
  const update = (missionUpdate: boolean) => character.apply(create(FactSchema, {
    region: Region.TW, body: { case: 'inventory', value: { ...player, sourceMs, liveCapture: true, missionUpdate,
      progress: { dailyReset: sourceMs + 1000n, daily: [{ key: 1n, count: missionUpdate ? 2n : 1n }] },
    } },
  }))
  const visible = () => {
    const view = mount(ProgressView, { props: { progress: character.inventory!.progress!, sourceMs, live: true } })
    const shown = view.find('tbody').exists()
    view.unmount()
    return shown
  }
  try {
    entity(EntityAction.UPSERT)
    update(false)
    await nextTick()
    vi.setSystemTime(Number(sourceMs + 1000n))
    const shared = serialize(character)
    expect(visible()).toBe(false)
    expect(serialize(character)).toBe(shared)
    vi.setSystemTime(Number(sourceMs))
    update(true)
    await nextTick()
    expect(visible()).toBe(false)
    const refreshed = serialize(character)
    character.reset()
    Object.assign(character, deserialize(refreshed))
    await nextTick()
    expect(visible()).toBe(false)
    entity(EntityAction.REMOVE)
    entity(EntityAction.UPSERT)
    update(false)
    await nextTick()
    expect(visible()).toBe(true)
  } finally {
    vi.useRealTimers()
  }
})

it('shows only public personal job instances and keeps unknown data distinct from zero', async () => {
  const core = useCoreStore()
  core.combatFacts.acceptProcess(1n)
  core.combatFacts.acceptSourceStarted(1n, 1n)
  core.character.apply(create(FactSchema, {
    region: Region.TW, sourceGeneration: 1n, body: { case: 'zone', value: { zoneGeneration: 1n } },
  }))
  const job = { key: 'Test_A', category: 'Special', difficulty: 'Easy', objective: '採集', partTimeId: 11 }
  const page = create(ContentReplySchema, {
    status: ContentStatus.OK, body: { case: 'page', value: { items: [
      { body: { case: 'partTimeJob', value: job } },
      { body: { case: 'partTimeJob', value: { ...job, key: 'Test_B', partTimeId: 12 } } },
    ] } },
  })
  const missing = create(ContentReplySchema)
  vi.spyOn(content, 'queryContent').mockResolvedValueOnce(missing).mockResolvedValue(page)
  const row = { key: 44n, partTimeId: 11, count: 1n, other: 9n, timeRaw: 1700000600000n }
  const progress = create(PersonalProgressSchema, { questsReady: true, quests: [
    { ...row, questInstance: 1n, claimed: false, acceptedMs: 1700000000050n },
    { ...row, questInstance: 2n, claimed: true, acceptedMs: 0n },
    { ...row, questInstance: 3n, acceptedMs: -1n },
    { ...row, questInstance: 4n, partTimeId: 0 },
    { ...row, questInstance: 5n, partTimeId: 99 },
    { key: 7n, questInstance: 6n },
  ] })
  const view = mount(ProgressView, { props: { progress, sourceMs: 1700000000000n } })
  expect(view.find('[data-my-jobs]').exists()).toBe(true)
  await view.get('[data-my-jobs]').trigger('click')
  await flushPromises()
  const panel = view.get('.my-jobs')
  expect(panel.findAll('tbody tr')).toHaveLength(3)
  expect(panel.text()).not.toContain('Test_B')
  expect(panel.find('[data-missing-job]').exists()).toBe(true)
  expect(panel.get('[data-expiry]').text()).toContain('2023')
  expect(panel.get('[data-stack]').text()).toContain('9')
  const settings = useSettingsStore()
  for (const [locale, label] of [['en', 'No acceptance time recorded'], ['ja', '受注時刻の記録なし'], ['zh-TW', '未記錄接取時間']] as const) {
    settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
    await nextTick()
    expect(panel.get('[data-accepted="unrecorded"]').text()).toBe(label)
    expect(panel.get('[data-job-count]').text()).toContain('3 / 3')
  }
  for (const [filter, accepted] of [['pending', 'recorded'], ['rewarded', 'unrecorded'], ['unrecorded', 'unrecorded']]) {
    await panel.get('select').setValue(filter)
    expect(panel.findAll('tbody tr')).toHaveLength(1)
    expect(panel.get('[data-accepted]').attributes('data-accepted')).toBe(accepted)
  }
  await panel.get('select').setValue('all')
  expect(panel.get('[data-accepted="unknown"]').text()).not.toContain('1970')
  for (const search of ['特殊', '採集', 'test_a', '簡單']) {
    await panel.get('input[type=search]').setValue(search)
    expect(panel.findAll('tbody tr')).toHaveLength(3)
  }
  await panel.get('input[type=search]').setValue('test_b')
  expect(panel.findAll('tbody tr')).toHaveLength(0)
  await view.findAll('button').find(b => b.text().includes('日誌'))!.trigger('click')
  await flushPromises()
  expect(view.findAll('tbody tr')).toHaveLength(6)
  expect(view.findAll('[data-quest-job]')).toHaveLength(3)
  await view.get('input[type=search]').setValue('Test_A')
  expect(view.findAll('tbody tr')).toHaveLength(3)
  view.unmount()
})

it('keeps missing, invalidated and verified empty job lists separate across late replies', async () => {
  const core = useCoreStore()
  core.combatFacts.acceptProcess(1n)
  core.combatFacts.acceptSourceStarted(1n, 1n)
  core.character.apply(create(FactSchema, {
    region: Region.TW, sourceGeneration: 1n, body: { case: 'zone', value: { zoneGeneration: 1n } },
  }))
  const job = { key: 'OnlyOld', category: 'Special', difficulty: 'Easy', objective: '採集', partTimeId: 11 }
  const page = create(ContentReplySchema, {
    status: ContentStatus.OK, body: { case: 'page', value: { items: [
      { body: { case: 'partTimeJob', value: job } },
    ] } },
  })
  const missing = create(ContentReplySchema)
  let finish!: (result: typeof page) => void
  const slow = new Promise<typeof page>(resolve => { finish = resolve })
  const query = vi.spyOn(content, 'queryContent').mockResolvedValueOnce(missing)
    .mockReturnValueOnce(slow).mockResolvedValue(missing)
  const progress = create(PersonalProgressSchema, { questsReady: true, quests: [
    { key: 1n, partTimeId: 11, questInstance: 8n, claimed: false, acceptedMs: 1700000000000n },
  ] })
  const view = mount(ProgressView, { props: { progress } })
  await view.get('[data-my-jobs]').trigger('click')
  expect(view.get('.my-jobs').text()).toContain('正在讀取')
  core.combatFacts.acceptSourceStarted(1n, 2n)
  finish(page)
  await flushPromises()
  expect(view.text()).not.toContain('OnlyOld')
  expect(view.get('.my-jobs').text()).toContain('未取得兼職資料')
  expect(view.find('[data-empty-job]').exists()).toBe(false)
  query.mockResolvedValue(page)
  await view.get('.my-jobs button').trigger('click')
  await flushPromises()
  await view.setProps({ progress: create(PersonalProgressSchema, { questsReady: true, quests: [
    { key: 1n, questInstance: 8n, partTimeId: 0 },
  ] }) })
  expect(view.get('[data-empty-job]').text()).toContain('沒有可顯示')
  await view.setProps({ progress: create(PersonalProgressSchema) })
  expect(view.get('.my-jobs').text()).toContain('無法確認')
  expect(view.find('[data-job-count]').exists()).toBe(false)
  view.unmount()
})
