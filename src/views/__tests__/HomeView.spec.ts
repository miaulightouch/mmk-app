import { create } from '@bufbuild/protobuf'
import { flushPromises, mount, RouterLinkStub, enableAutoUnmount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { RouterView } from 'vue-router'
import router from '../../router'
import { combatClient } from '../../combat/client'
import { at, sample } from '../../combat/__tests__/fixture'
import { VersionStatusSchema } from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../../stores/core'
import { useCombatStore } from '../../stores/combat'
import HomeView from '../HomeView.vue'

enableAutoUnmount(afterEach)
beforeEach(() => {
  localStorage.clear()
  vi.spyOn(navigator, 'language', 'get').mockReturnValue('zh-TW')
  setActivePinia(createPinia())
  vi.spyOn(combatClient, 'current').mockResolvedValue(sample())
  vi.spyOn(combatClient, 'query').mockResolvedValue(sample())
})
afterEach(() => vi.restoreAllMocks())

function home() {
  return mount(HomeView, { global: { stubs: { RouterLink: RouterLinkStub } } })
}

describe('HomeView', () => {
  it('explains how to restore a missing portable core', async () => {
    const core = useCoreStore()
    core.state = { kind: 'NotFound' }
    const view = home()
    await flushPromises()
    expect(view.get('.report').text()).toContain('mmk-core.exe')
    expect(view.get('.report').text()).toContain('同一')
    core.state = null
    await flushPromises()
    expect(view.text()).not.toContain('mmk-core.exe')
  })

  it('opens recordings without offering live capture or changing the live region', async () => {
    localStorage.setItem('mmk.region', 'TW')
    const core = useCoreStore()
    const view = home()
    core.mode = 'recording'
    await flushPromises()
    expect(view.get('div.sourcebar button').attributes('disabled')).toBeDefined()
    expect(view.find('form.sourcebar input').exists()).toBe(true)
    await view.get('div.sourcebar select').setValue('JP')
    expect(core.region).toBe('JP')
    expect(localStorage.getItem('mmk.region')).toBe('TW')
  })

  it('shows the app name and links to diagnostics', () => {
    const view = home()
    expect(view.text()).toContain('MMK')
    expect(view.findAllComponents(RouterLinkStub).some(link => link.props('to') === '/diagnostics')).toBe(true)
  })

  it('activity without hits never draws a DPS line or fills in missing measurements', async () => {
    const view = home()
    await flushPromises()
    expect(view.text()).toContain('無可驗證的傷害資料')
    expect(view.get('[data-testid="casts"]').text()).toContain('3')
    expect(view.find('[data-testid="dps-line"]').exists()).toBe(false)
    expect(view.get('footer').text()).toMatch(/CPU\s*—\s*RAM\s*—/)
    expect(view.get('footer').text()).toContain('擷取中')
    await useCombatStore().seek(useCombatStore().first)
    expect(view.get('footer').text()).toContain('擷取中')
  })

  it.each([0, 2])('disabled models keep available events (%i casts)', async n => {
    useCoreStore().version = create(VersionStatusSchema, { disabledModels: [13] })
    vi.mocked(combatClient.query).mockResolvedValue(sample({
      total: n, casts: n, trend: sample().trend.slice(0, n), rows: sample().rows.slice(0, n),
    }))
    const view = home()
    await flushPromises()
    expect(view.text()).toContain('部分模型已停用')
    expect(view.get('[data-testid="casts"]').text()).toContain(String(n))
    expect(view.findAllComponents(RouterLinkStub).some(link => link.props('to') === '/diagnostics')).toBe(true)
  })

  it('labels synthetic events and process diagnostics separately from recording content', async () => {
    useCoreStore().disabledModelSource = 0n
    vi.mocked(combatClient.query).mockResolvedValue(sample({
      rows: [{ tsNs: '1', ingestOrder: '0', kind: 'synthetic', seq: '1' }],
      synthetic: true, completeness: 'incomplete',
    }))
    const view = home()
    await flushPromises()
    expect(view.text()).toContain('合成資料')
    expect(view.text()).toContain('資料不完整')
    expect(view.text()).toContain('部分模型已停用')
  })

  it('warns only for the current recording and labels unscoped legacy reports', async () => {
    const core = useCoreStore()
    core.combatFacts.acceptSourceStarted(1n, 1n)
    core.version = create(VersionStatusSchema)
    core.disabledModelSource = 1n
    const view = home()
    await flushPromises()
    expect(view.text()).toContain('來源 1 · 部分模型已停用')
    core.combatFacts.acceptSourceStarted(1n, 2n)
    await flushPromises()
    expect(view.text()).not.toContain('部分模型已停用')
    core.version = create(VersionStatusSchema, { disabledModels: [13] })
    await flushPromises()
    expect(view.text()).toContain('來源未確認')
  })

  it('never substitutes another actor for an unidentified local character', async () => {
    const view = home()
    await flushPromises()
    const store = useCombatStore()
    await store.lastThirty()
    await view.get('[data-testid="scope"]').trigger('click')
    expect(view.get('[data-testid="scope"]').text()).toBe('個人')
    expect(view.text()).toContain('無法確認本人')
    expect(view.find('[data-testid="casts"]').exists()).toBe(false)
    expect(view.find('[data-testid="ranking"]').exists()).toBe(false)
    expect(store.recent).toBe(true)
    expect(store.page?.target).toEqual(sample().target)
    await view.get('.tools button:last-child').trigger('click')
    expect(store.recent).toBe(false)
  })

  it('keeps the sidebar icon and active locale in sync with the controls', async () => {
    const view = home()
    await view.get('[aria-controls="sidebar"]').trigger('click')
    expect(view.get('[aria-controls="sidebar"]').attributes('aria-expanded')).toBe('true')
    expect(view.find('[data-testid="sidebar-fill"]').exists()).toBe(true)
    useCombatStore().locale = 'en'
    await flushPromises()
    expect(view.text()).toContain('Damage ranking')
    expect(view.get('.sourcebar select').attributes('aria-label')).toBe('Server')
    await view.findAll('.sourcebar button')[2]!.trigger('click')
    expect(view.find('[aria-label="Recording path"]').exists()).toBe(true)
    useCombatStore().locale = 'ja'
    await flushPromises()
    expect(view.text()).toContain('ダメージランキング')
    expect(view.find('[aria-label="記録ファイルのパス"]').exists()).toBe(true)
  })
})

it('personal mode uses only verified local casts even on another detail page', async () => {
  vi.mocked(combatClient.query).mockResolvedValue(sample({
    rows: [], hasHits: true, synthetic: true,
    trend: sample().trend.map((point, i) => ({ ...point, localCasts: i === 1 ? 1 : 0 })),
  }))
  const view = home()
  await flushPromises()
  expect(view.text()).toContain('命中紀錄尚未完成驗證')
  expect(view.text()).toContain('合成資料')
  await view.get('[data-testid="scope"]').trigger('click')
  expect(view.get('[data-testid="casts"]').text()).toContain('1')
  expect(view.find('[data-testid="ranking"]').exists()).toBe(false)
  expect(view.text()).not.toContain('命中紀錄尚未完成驗證')
})

it('advances only the observed position with animation frames and stops advancing when paused', async () => {
  const frames = new Map<number, FrameRequestCallback>()
  let serial = 0
  vi.spyOn(window, 'requestAnimationFrame').mockImplementation(cb => {
    frames.set(++serial, cb)
    return serial
  })
  vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(id => { frames.delete(id) })
  async function advance(time: number) {
    const queued = [...frames.values()]
    frames.clear()
    queued.forEach(cb => cb(time))
    await flushPromises()
  }
  const view = home()
  await flushPromises()
  const store = useCombatStore()
  await view.get('[aria-label="回退 10 秒"]').trigger('click')
  await view.get('[aria-label="播放速度"]').setValue('2')
  await view.get('[aria-label="播放"]').trigger('click')
  await advance(100)
  const reads = vi.mocked(combatClient.query).mock.calls.length
  for (let t = 110; t <= 1100; t += 10) await advance(t)
  expect(vi.mocked(combatClient.query).mock.calls.length - reads).toBeLessThan(10)
  expect(store.last - store.head).toBe(8_000_000_000n)
  await view.get('[aria-label="暫停"]').trigger('click')
  await advance(2100)
  const paused = vi.mocked(combatClient.query).mock.lastCall?.[0]
  expect(paused?.range?.endNs).toBe(String(store.head + 1n))
  expect(store.last - store.head).toBe(8_000_000_000n)
  expect(store.source?.ended).toBe(false)
})

it('lists only the current snapshot and shows a red dot only during capture', async () => {
  const view = home()
  await flushPromises()
  const button = view.get('[aria-controls="recordings"]')
  await button.trigger('click')
  expect(view.findAll('#recordings button')).toHaveLength(1)
  expect(button.find('.recording').exists()).toBe(true)
  useCoreStore().region = 'JP'
  await flushPromises()
  expect(button.text()).toContain('TW')
  expect(button.text()).not.toContain('JP')
  await view.get('#recordings button').trigger('click')
  expect(view.find('#recordings').exists()).toBe(false)
  const ended = sample({ ended: true, version: '2' })
  vi.mocked(combatClient.current).mockResolvedValue(ended)
  vi.mocked(combatClient.query).mockResolvedValue(ended)
  await useCombatStore().refresh()
  expect(button.find('.recording').exists()).toBe(false)
  expect(view.text()).not.toContain('設定')
})

it('labels the actual source bin interval in both scopes', async () => {
  vi.mocked(combatClient.query).mockResolvedValue(sample({
    trend: sample().trend.map(bin => ({ ...bin, localCasts: 1 })),
  }))
  const view = home()
  await flushPromises()
  expect(view.get('.chart h2').text()).toContain('50 秒')
  await view.get('[data-testid="scope"]').trigger('click')
  expect(view.get('.chart h2').text()).toContain('50 秒')
})

it.each([
  ['en-GB', 'Damage ranking'], ['ja-JP', 'ダメージランキング'], ['fr', '傷害排名'],
])('selects the available language from the webview (%s)', (locale, expected) => {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue(locale)
  expect(home().text()).toContain(expected)
})

it('keeps a partial personal total unknown while showing the proven bins', async () => {
  vi.mocked(combatClient.query).mockResolvedValue(sample({
    trend: sample().trend.map((p, i) => ({ ...p, localCasts: i === 0 ? 1 : null })),
  }))
  const view = home()
  await flushPromises()
  await view.get('[data-testid="scope"]').trigger('click')
  expect(view.get('[data-testid="casts"]').text()).toContain('—')
  expect(view.find('.plot').exists()).toBe(true)
})

it('pausing invalidates a pending full read while capture grows', async () => {
  const view = home()
  await flushPromises()
  const store = useCombatStore()
  const slow = Promise.withResolvers<ReturnType<typeof sample>>()
  const newer = sample({ version: '2', lastTsNs: String(store.last + 20_000_000_000n), casts: 5 })
  const boundary = store.head + 1n
  vi.mocked(combatClient.current).mockResolvedValue(newer)
  vi.mocked(combatClient.query).mockReturnValueOnce(slow.promise)
    .mockImplementation(async q => ({ ...newer, range: q.range ?? null, casts: q.range ? 3 : 5 }))
  const reading = store.refresh()
  await vi.waitFor(() => expect(combatClient.query).toHaveBeenCalledTimes(2))
  await view.get('[aria-label="暫停"]').trigger('click')
  slow.resolve(newer)
  await reading
  expect(store.page?.range?.endNs).toBe(String(boundary))
  expect(store.page?.casts).toBe(3)
  expect(store.last - store.head).toBe(20_000_000_000n)
})

it.each([
  ['zh-TW', '等待資料'], ['en-US', 'Waiting for data'], ['ja-JP', 'データ待機中'],
])('describes waiting for data with no source (%s)', async (locale, expected) => {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue(locale)
  vi.mocked(combatClient.current).mockResolvedValue(null)
  const view = home()
  await flushPromises()
  expect(view.get('[aria-controls="recordings"]').text()).toContain(expected)
})

it('shares selection, playback and scope across the analysis route and updates every panel', async () => {
  const all = sample()
  vi.mocked(combatClient.query).mockImplementation(async q => {
    const count = q.range?.startNs === at(50) ? 2 : 3
    return sample({
      range: q.range ?? null, casts: count, total: count,
      rows: all.rows.slice(-count).reverse(), trend: all.trend.slice(-count),
      skills: [{ skillId: '8', casterInstanceId: '5', casts: count }],
      players: [{ instanceId: '5', casts: count }],
    })
  })
  await router.push('/')
  const view = mount(RouterView, { global: { plugins: [router] } })
  await flushPromises()
  const store = useCombatStore()
  const playback = view.get('.transport').element
  await store.select({ startNs: at(50), endNs: String(store.last + 1n) })
  await view.get('[data-testid="scope"]').trigger('click')
  await view.get('nav a[href="/analysis"]').trigger('click')
  await flushPromises()
  expect(view.get('.transport').element).toBe(playback)
  expect(view.find('[data-testid="scope"]').exists()).toBe(false)
  expect(view.text()).not.toContain('事件時間軸')
  expect(view.text()).not.toContain('事件明細')
  expect(view.get('[data-testid="casts"]').text()).toContain('2')
  expect(store.selection?.startNs).toBe(at(50))
  await view.get('#tab-hit').trigger('click')
  expect(view.text()).toContain('無可驗證的傷害資料')
  await view.get('#tab-dps').trigger('click')
  await view.get('.tools button:last-child').trigger('click')
  await flushPromises()
  expect(view.get('[data-testid="casts"]').text()).toContain('3')
  await router.push('/')
  expect(store.personal).toBe(true)
})

it('keeps source activity without assigning observed health loss as damage', async () => {
  vi.mocked(combatClient.query).mockResolvedValue(sample({
    rows: [{ kind: 'healthObservation', tsNs: at(10), ingestOrder: '1', previousHp: '80', currentHp: '50', targetInstanceId: '2' }],
    casts: 0, trend: [{ ...sample().trend[0]!, casts: 0, healthObservations: 1 }],
  }))
  const view = mount(HomeView, { props: { analysis: true }, global: { stubs: { RouterLink: RouterLinkStub } } })
  await flushPromises()
  expect(view.get('.cards div:nth-child(2) strong').text()).toBe('—')
  expect(view.get('.chart h2').text()).toContain('事件次數')
  expect(view.find('[data-testid="dps-line"]').exists()).toBe(false)
})
