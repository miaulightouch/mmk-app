import { enableAutoUnmount, flushPromises, mount, RouterLinkStub } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import * as content from '../../core/content'
import { useCoreStore } from '../../stores/core'
import { create } from '@bufbuild/protobuf'
import { ContentReplySchema, ContentStatus } from '../../proto/gen/mmk_pb'
import { combatClient, type HitDetail, type Metrics, type Page, type EncounterPoint } from '../../combat/client'
import { at, first, sample } from '../../combat/__tests__/fixture'
import { useCombatStore } from '../../stores/combat'
import Playback from '../../combat/Playback.vue'
import AnalysisView from '../AnalysisView.vue'
import HomeView from '../HomeView.vue'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())
const target = sample().target
const selector = { target, version: '1', firstTsNs: at(0), firstIngestOrder: '1' }
const range = { startNs: at(0), endNs: at(2) }
function measures(damage: string | null): Metrics {
  return { damage, hits: damage ? 1 : 0, casts: 0, critical: .5, combo: null, followUp: null,
    strong: null, estimatedDamage: null, shieldAbsorbed: null, dps: damage ? Number(damage) / 2 : null, share: null }
}
function fight(filtered = false): Page {
  const people = (filtered ? [60, 40] : [60, 40, 30, 30]).map((damage, i) => ({
    instanceId: String(i + 1), ...measures(String(damage)),
  }))
  const total = measures(filtered ? '100' : '160')
  const points: EncounterPoint[] = people.map(({ instanceId, damage }, i) => ({
    tsNs: at(i), ingestOrder: instanceId, kind: 'hit', hitId: instanceId, playerInstanceId: instanceId,
    damage: damage!, skillId: '9', localInstanceId: '2',
  }))
  points.push({ kind: 'skillCast', tsNs: at(1), ingestOrder: '6', skillId: '7', playerInstanceId: '2',
    casterInstanceId: '2', localInstanceId: '2' })
  return sample({
    synthetic: true, latestEncounter: selector, encounter: selector, hasHits: true, lastTsNs: at(4),
    range: filtered ? range : null,
    stats: { ...total, players: people, skills: people.map(p => ({ ...p, skillId: '9' })),
      ranking: null, unattributed: measures(null) },
    analysis: { startNs: at(0), endNs: at(filtered ? 2 : 4), durationNs: filtered ? '2000000000' : '4000000000',
      points, localInstanceId: '2', end: { reason: 'recordingEof', tsNs: at(4) } },
  })
}

it('marks only the battle closed by a boss appearance in each locale', async () => {
  const store = useCombatStore()
  const battle = { firstTsNs: at(0), lastTsNs: at(1), firstIngestOrder: '1', lastIngestOrder: '2',
    hits: 2, idleEndNs: null }
  store.page = sample({ battles: [
    { ...battle, end: { reason: 'boss', tsNs: at(2), ingestOrder: '3' } },
    { ...battle, firstTsNs: at(2), lastTsNs: at(3), firstIngestOrder: '4', lastIngestOrder: '5', end: null },
  ] })
  const view = mount(Playback)
  for (const [locale, marker] of [['zh-TW', '王出現'], ['ja', 'ボス出現'], ['en', 'Boss appeared']] as const) {
    store.locale = locale
    await flushPromises()
    expect(view.get('option[value="0"]').text()).toContain(marker)
    expect(view.get('option[value="1"]').text()).not.toContain(marker)
  }
})

function detail(id: string): HitDetail {
  const current: HitDetail['current'] = {
    kind: 'hit', tsNs: at(Number(id) - 1), ingestOrder: id, hitId: id, revision: 1, damage: '30',
    attackerInstanceId: id, targetInstanceId: null, sourceKind: 0, sourceId: null, estimated: false,
    countable: true, flags: [], shieldAbsorbed: null,
  }
  return { current, revisions: [current], target, version: '1' }
}
beforeEach(() => {
  setActivePinia(createPinia())
  useCombatStore().locale = 'zh-TW'
  vi.spyOn(combatClient, 'current').mockResolvedValue(fight())
  vi.spyOn(combatClient, 'query').mockImplementation(async q => ({
    ...fight(!!q.range), range: q.range ?? null, encounter: q.encounter,
  }))
  vi.spyOn(combatClient, 'hit').mockImplementation(async (_, id) => detail(id))
})
async function open(analysis = true) {
  const view = mount(HomeView, { props: { analysis }, global: { stubs: { RouterLink: RouterLinkStub } } })
  await flushPromises()
  return view
}

it('restricts live ranking and lines to confirmed membership at each hit, while analysis covers all players', async () => {
  const page = fight()
  page.stats!.ranking = [{ ...page.stats!.players[1]! }]
  page.analysis!.points[1]!.partyMember = true
  page.analysis!.points.push({ ...page.analysis!.points[1]!, partyMember: false, tsNs: at(3), ingestOrder: '7' })
  vi.mocked(combatClient.query).mockResolvedValue(page)
  const view = await open(false)
  expect(view.findAll('.ranking [data-player]')).toHaveLength(4)
  await view.get('[data-testid="party-only"]').trigger('click')
  await vi.waitFor(() => expect(view.findAll('[data-testid="dps-line"]')).toHaveLength(1))
  expect(view.get('.ranking [data-player]').attributes('data-player')).toBe('2')
  expect(view.get('.ranking').text()).toContain('隊伍')
  await view.setProps({ analysis: true })
  expect(view.findAll('.ranking [data-player]')).toHaveLength(4)
})

it('range updates all combat panels', async () => {
  const view = await open()
  expect(view.findComponent(AnalysisView).exists()).toBe(true)
  expect(view.text()).toContain('只統計到錄檔結尾')
  await useCombatStore().select(range)
  expect(view.text()).not.toContain('只統計到錄檔結尾')
  const total = Number(view.get('.cards div:nth-child(2) strong').text())
  const skillTotal = view.findAll('.casting [data-damage]').reduce((sum, row) => sum + Number(row.attributes('data-damage')), 0)
  expect(view.findAll('.casting .track i')).toHaveLength(1)
  await view.get('#tab-hit').trigger('click')
  const hitRows = view.findAll('[data-hit]').length
  expect([total, skillTotal, hitRows]).toEqual([100, 100, 2])
  expect(view.text()).not.toContain('事件明細')
})

it('keeps pre-hit layers and codes visible while the source catalog warms up', async () => {
  useCoreStore().combatFacts.acceptSourceStarted(1n, 1n)
  vi.mocked(combatClient.hit).mockImplementation(async (_, id) => ({
    ...detail(id), observation: { attack: null, damageAttack: null, defence: null, ratio: null,
      active: [{ side: 'attack', effect: '71', caster: null, previous: null, count: 3, elapsedMs: 0, consumedBy: null }] },
  }))
  const lookup = vi.spyOn(content, 'queryContent')
    .mockResolvedValueOnce(create(ContentReplySchema, { status: ContentStatus.NOT_READY }))
    .mockResolvedValue(create(ContentReplySchema, { status: ContentStatus.OK,
      body: { case: 'names', value: { items: [{ status: ContentStatus.OK, text: '緩速' }] } } }))
  const view = await open()
  await view.get('#tab-hit').trigger('click')
  await flushPromises()
  expect(view.get('.breakdown').text()).toContain('#71')
  await vi.waitFor(() => expect(view.get('.breakdown').text()).toContain('緩速 #71'))
  expect(lookup).toHaveBeenCalledTimes(2)
})

it('shows only proven modifiers and stack origins', async () => {
  const data: HitDetail = { ...detail('3'), baseDamage: '20',
    modifiers: [{ name: 'A', damage: '10' }],
    stacks: [{ name: 'A', count: 2, source: '1', destination: '3' },
      { name: 'A', count: 1, source: '2', destination: '3' },
      { name: 'B', count: 2, source: '3', destination: '4' }] }
  vi.mocked(combatClient.hit).mockImplementation(async (_, id) => id === '3' ? data : detail(id))
  const view = await open()
  await view.get('#tab-hit').trigger('click')
  await view.get('[data-hit="3"]').trigger('click')
  await flushPromises()
  expect(view.get('.breakdown').text()).toContain('20')
  expect(view.findAll('[data-origin]').map(n => n.attributes('data-origin'))).toEqual(['1', '2'])
  expect(view.findAll('[data-destination]')).toHaveLength(1)
  expect(view.findAll('[marker-end]')).toHaveLength(3)
  await view.get('[data-origin="2"]').trigger('click')
  await flushPromises()
  expect(view.findAll('[data-origin]')).toHaveLength(0)
  expect(view.find('.flows').exists()).toBe(false)
  expect(view.get('[data-hit="2"]').attributes('aria-pressed')).toBe('true')
})

it('limits only curves and keeps one color per instance, including ties and shared skills', async () => {
  const view = await open(false)
  await vi.waitFor(() => expect(view.findAll('[data-testid="dps-line"]')).toHaveLength(3))
  const select = view.get('[aria-label="DPS 顯示人數"]')
  await select.setValue('10')
  await vi.waitFor(() => expect(view.findAll('[data-testid="dps-line"]')).toHaveLength(4))
  await select.setValue('1')
  expect(view.findAll('.ranking [data-player]')).toHaveLength(4)
  expect(view.findAll('.skills [data-player]')).toHaveLength(4)
  expect(view.get('.skills .share').text()).toBe('37.5%')
  await view.get('.ranking .job').trigger('focus')
  expect(view.get('[role="tooltip"]').text()).toContain('未知')
  expect(view.findAll('.skills [data-player]')).toHaveLength(4)
  await view.get('.ranking .name').trigger('click')
  expect(view.findAll('.skills [data-player]')).toHaveLength(1)
  expect(view.get('.skills .share').text()).toBe('100.0%')
  await view.get('.skills .reset').trigger('click')
  expect(view.findAll('.skills [data-player]')).toHaveLength(4)
  await view.get('.scope').trigger('click')
  expect(view.find('.ranking').exists()).toBe(false)
  expect(view.get('.skills [data-player]').attributes('data-player')).toBe('2')
  expect(view.get('.skills .share').text()).toBe('100.0%')
  expect(view.get('.cards div:nth-child(3) strong').text()).toBe('50.0%')
  expect(view.get('.cards div:nth-child(4) strong').text()).toBe('—')
})

it('discards a delayed detail after a seek and never discloses later hits or settlement', async () => {
  const store = useCombatStore()
  await store.refresh()
  const slow = Promise.withResolvers<HitDetail>()
  vi.mocked(combatClient.hit).mockReturnValueOnce(slow.promise)
  const reading = store.inspectHit('3')
  await store.seek(first + 1_999_999_999n)
  slow.resolve(detail('3'))
  await reading
  expect(store.detail).toBeNull()
  expect(store.encounter?.end).toBeNull()
  expect(store.encounter?.points.filter(p => p.kind === 'hit')).toHaveLength(2)
})


it('keeps a selected interval inside the original time axis, and does not reset colors on revision', async () => {
  const view = await open()
  const store = useCombatStore()
  const selected = view.get('.ranking [data-player="2"]').attributes('style')
  await store.select(range)
  await new Promise(requestAnimationFrame)
  expect(view.get('.plot').attributes('data-right')).toBe(at(4))
  const changed = fight()
  const updated = { ...selector, version: '2' }
  changed.latestEncounter = changed.encounter = updated
  changed.version = '2'
  changed.analysis!.points = changed.analysis!.points.filter(p => p.kind !== 'hit' || p.hitId !== '1')
  changed.stats!.players.shift()
  vi.mocked(combatClient.current).mockResolvedValue(changed)
  vi.mocked(combatClient.query).mockResolvedValue(changed)
  await store.select(null)
  expect(view.get('.ranking [data-player]').attributes('data-player')).toBe('2')
  expect(view.get('.ranking [data-player]').attributes('style')).toBe(selected)
  await view.get('#tab-hit').trigger('click')
  expect(view.find('[data-hit="1"]').exists()).toBe(false)
})

it('never labels a zero-length playback instant with a high artificial DPS', async () => {
  recording([0,1,2],4)
  const store = useCombatStore()
  const view = await open()
  await store.seek(first)
  expect(view.get('.cards strong').text()).toBe('—')
  expect(view.findAll('[data-testid="dps-line"]')).toHaveLength(0)
})

it('uses real source progress while waiting for idle, including a tail selection beyond the last fact', async () => {
  const page = fight()
  page.observedThroughNs = at(12)
  Object.assign(page.analysis!, { endNs: at(12), durationNs: '12000000000', end: null })
  vi.mocked(combatClient.current).mockResolvedValue(page)
  vi.mocked(combatClient.query).mockImplementation(async q => ({...page, range:q.range ?? null}))
  const store = useCombatStore()
  await store.refresh()
  expect(store.last).toBe(BigInt(at(12)))
  await store.select({startNs:at(7),endNs:at(11)})
  expect(store.encounter?.range?.endNs).toBe(at(11))
  expect(store.encounter?.points).toHaveLength(0)
})

it('discards stale detail for a replaced source, including a reused player and hit ID', async () => {
  const store = useCombatStore()
  await store.refresh()
  const slow = Promise.withResolvers<HitDetail>()
  vi.mocked(combatClient.hit).mockReturnValueOnce(slow.promise)
  const inspect = store.inspectHit('3')
  const page = fight()
  page.target = { session: { process: '4', source: '2' } }
  page.latestEncounter = page.encounter = { ...selector, target: page.target }
  vi.mocked(combatClient.current).mockResolvedValue(page)
  vi.mocked(combatClient.query).mockResolvedValue(page)
  await store.refresh()
  slow.resolve(detail('3'))
  await inspect
  expect(store.detail).toBeNull()
  expect(store.encounter?.target).toEqual(page.target)
})

it('keeps nearby hits distinct at every interval and navigates partial consumption and revisions', async () => {
  const page = fight()
  page.analysis!.points[1]!.tsNs = String(first + 45000000n)
  page.analysis!.points[2]!.tsNs = String(first + 87000000n)
  vi.mocked(combatClient.query).mockResolvedValue(page)
  const evidence = detail('2')
  evidence.stacks = [{ name:'A', count:1, source:'2', destination:'3' },
    { name:'A', count:2, source:'2', destination:'4' }, { name:'B', count:1, source:null, destination:'2' }]
  evidence.revisions.push({ ...evidence.current, revision:2, countable:false, damage:null })
  vi.mocked(combatClient.hit).mockImplementation(async (_,id) => id==='2' ? evidence : detail(id))
  const view = await open()
  const menu = view.get<HTMLSelectElement>('[aria-label="DPS 統計間隔"]')
  expect(menu.element.value).toBe('10')
  for (const n of ['1','19','30']) {
    await menu.setValue(n)
    expect(view.findAll('.ranking [data-player]')).toHaveLength(4)
    await view.get('#tab-hit').trigger('click')
    expect(view.findAll('[data-hit]')).toHaveLength(4)
    await view.get('[data-hit="2"]').trigger('click')
    await flushPromises()
    expect(view.get('.proof').text()).toContain('00:00.045')
    expect(view.get('.history').text()).toContain('撤回')
    expect(view.findAll('[data-origin]')).toHaveLength(0)
    expect(view.findAll('[data-destination]')).toHaveLength(2)
    await view.get('[data-destination="3"]').trigger('click')
    expect(view.get('.proof').text()).toContain('00:00.087')
    await view.get('#tab-dps').trigger('click')
  }
})


it('distinguishes matching labels and only shows the observed positive hit flags', async () => {
  const page = fight()
  page.stats!.players.forEach(p => p.playerName = '同名')
  vi.mocked(combatClient.query).mockResolvedValue(page)
  const hit = detail('4')
  hit.current.flags = [1, 2]
  vi.mocked(combatClient.hit).mockResolvedValue(hit)
  const view = await open()
  expect(new Set(view.findAll('.ranking .name').map(el => el.text())).size).toBe(4)
  await view.get('#tab-hit').trigger('click')
  await flushPromises()
  expect(view.get('.hero').text()).toContain('暴擊')
  expect(view.get('.hero').text()).toContain('破防')
  expect(view.get('.hero').text()).not.toContain('擊殺')
})

it('shows the independent floater rates and flags in each locale', async () => {
  const page = fight()
  for (const metrics of [page.stats!, page.stats!.players[0]!, page.stats!.skills[0]!])
    Object.assign(metrics, { strong: 0, rapid: .75 })
  vi.mocked(combatClient.query).mockResolvedValue(page)
  vi.mocked(combatClient.hit).mockImplementation(async (_, id) => {
    const hit = detail(id)
    const on = id === '4'
    if (id !== '2') hit.current.observedFlags = {
      critical: on, strong: on, rapid: on, killed: on, breakOccurred: on,
    }
    return hit
  })
  const view = await open(false)
  for (const table of ['.summary', '.skills', '.ranking']) {
    const text = view.get(table).text()
    expect(text).toContain('強擊率')
    expect(text).toContain('連擊率')
    expect(text).toContain('75.0%')
    expect(text).toMatch(/(?<!\d)0\.0%/)
  }
  await view.setProps({ analysis: true })
  await view.get('#tab-hit').trigger('click')
  for (const [locale, label] of [
    ['zh-TW', '暴擊 · 強擊 · 連擊 · 擊殺 · 觸發破防'],
    ['ja', 'クリティカル · 強撃 · 連撃 · 撃破 · ブレイク発生'],
    ['en', 'Critical · Strong hit · Rapid hit · Kill · Break triggered'],
  ] as const) {
    useCombatStore().locale = locale
    await flushPromises()
    expect(view.get('.hero').text()).toContain(label)
  }
  await view.get('[data-hit="3"]').trigger('click')
  await flushPromises()
  expect(view.get('.hero').text()).toContain('None of these five')
  await view.get('[data-hit="2"]').trigger('click')
  await flushPromises()
  expect(view.get('.hero').text()).not.toContain('None of these five')
})

it('keeps unknown DPS and personal identity distinct from a genuine zero hit', async () => {
  const page = fight()
  page.analysis!.localInstanceId = null
  page.analysis!.durationNs = page.analysis!.endNs = null
  page.stats!.players.forEach(p => p.dps = null)
  page.stats!.dps = null
  page.stats!.damage = '0'
  vi.mocked(combatClient.query).mockResolvedValue(page)
  const view = await open(false)
  expect(view.get('.cards div:nth-child(2) strong').text()).toBe('0')
  expect(view.get('.cards div:first-child strong').text()).toBe('—')
  expect(view.findAll('[data-testid="dps-line"]')).toHaveLength(0)
  await view.get('.scope').trigger('click')
  expect(view.get('.cards div:nth-child(2) strong').text()).toBe('—')
  expect(view.text()).toContain('無法確認本人')
  expect(view.findAll('.skills [data-player]')).toHaveLength(0)
})

// Synthetic range-sensitive transport. Compute totals from the requested
// half-open rows and keep the inclusive playback clock separate.
function recording(times: number[], stop: number, tail = stop, version = '1', firstId = 1) {
  const page = fight()
  const key = { ...selector, version, firstTsNs: at(times[0]!), firstIngestOrder: String(firstId) }
  const hits = times.map((s,i) => ({
    tsNs: at(s), hitId: String(firstId+i), playerInstanceId: String(firstId+i), localInstanceId: '1',
    kind: 'hit' as const, ingestOrder: String(firstId+i), skillId: '9', damage: '60',
  }))
  Object.assign(page, { lastTsNs: at(tail), observedThroughNs: at(tail), ended: true,
    latestEncounter: key, version, encounter: key })
  vi.mocked(combatClient.current).mockResolvedValue(page)
  vi.mocked(combatClient.query).mockImplementation(async q => {
    const range = q.range ?? null
    const start = BigInt(range?.startNs ?? key.firstTsNs)
    const exclusive = range ? BigInt(range.endNs) : BigInt(at(stop)) + 1n
    const end = !range || q.throughPlayhead ? exclusive - 1n : exclusive
    if (q.encounter && end > BigInt(at(stop))) throw 'invalid'
    const points = hits.filter(h => BigInt(h.tsNs) >= start && BigInt(h.tsNs) < exclusive)
    const seconds = Number(end - start) / 1e9
    const statsFor = (n: number) => ({
      ...measures(n ? String(n*60) : null), hits:n, dps:n && seconds ? n*60 / seconds : null,
    })
    const players = points.map(p => ({ instanceId:p.playerInstanceId, ...statsFor(1) }))
    return { ...page, range, encounter:q.encounter,
      stats:{ ...statsFor(points.length), players, ranking:null, unattributed:statsFor(0),
        skills:players.map(p => ({...p,skillId:'9'})) },
      analysis:{ startNs:String(start), endNs:String(end), durationNs:String(end-start), localInstanceId:'1',
        points, end:{ reason:tail === stop ? 'recordingEof' : 'idle',tsNs:at(stop) } },
    }
  })
}

it.each([
  [[0,12,12],12,0,3,15],
  [[0,10,20,30,40,40],40,10,5,10],
] as const)('recent includes every terminal tie at %j without extending the clock', async (times,stop,start,count,dps) => {
  recording([...times],stop)
  const store = useCombatStore()
  await store.refresh()
  await store.lastThirty()
  expect(store.encounter?.startNs).toBe(at(start))
  expect(store.encounter?.points).toHaveLength(count)
  expect(store.encounter?.stats.damage).toBe(String(count*60))
  expect(store.encounter?.stats.dps).toBe(dps)
  expect(store.encounter?.durationNs).toBe(String((stop-start)*1e9))
  await store.select({startNs:at(start),endNs:at(stop)})
  expect(store.encounter?.points).toHaveLength(count-2)
})

it('rewinds before the first hit without losing the replay tail or exposing future damage', async () => {
  recording([10], 20)
  const run = vi.mocked(combatClient.query).getMockImplementation()!
  vi.mocked(combatClient.query).mockImplementation(async q => {
    const result = await run(q)
    const before = q.range && BigInt(q.range.endNs) <= BigInt(at(10))
    return { ...result, hasEncounters: true, lastTsNs: at(10), latestEncounter: before ? null : result.latestEncounter }
  })
  const store = useCombatStore()
  await store.refresh()
  expect(store.last).toBe(BigInt(at(20)))
  await store.seek(first, true)
  expect(store.encounter).toBeNull()
  expect(store.detail).toBeNull()
  expect(store.last).toBe(BigInt(at(20)))
  await store.advance(15_000_000_000n, true)
  expect(store.head).toBe(BigInt(at(15)))
  expect(store.playing).toBe(true)
  expect(store.encounter?.points).toHaveLength(1)
  await store.advance(5_000_000_000n, true)
  expect(store.head).toBe(BigInt(at(20)))
  expect(store.playing).toBe(false)
  vi.mocked(combatClient.query).mockResolvedValue(sample({ version: '2', lastTsNs: at(10), observedThroughNs: at(20) }))
  vi.mocked(combatClient.current).mockResolvedValue(sample({ version: '2' }))
  await store.refresh()
  expect(store.last).toBe(BigInt(at(10)))
})

it('moves the recent window with playback past a settled encounter', async () => {
  recording([0,10],25,60)
  const store = useCombatStore()
  await store.refresh()
  await store.seek(BigInt(at(35)))
  await store.lastThirty()
  expect(store.encounter?.startNs).toBe(at(5))
  expect(store.encounter?.stats.dps).toBe(3)
  await store.latest()
  expect(store.encounter).toBeNull()
  expect(store.page?.range?.startNs).toBe(at(30))
})

it('keeps zero elapsed time at first hit or clipped selection start and includes all cursor ties', async () => {
  recording([0,8,8,12],12)
  const store = useCombatStore()
  await store.refresh()
  await store.seek(first)
  await store.lastThirty()
  expect(store.encounter?.durationNs).toBe('0')
  expect(store.encounter?.stats.dps).toBeNull()
  expect(store.encounter?.stats.damage).toBe('60')
  await store.latest()
  await store.select({startNs:at(8),endNs:at(11)})
  await store.seek(BigInt(at(8)))
  expect(store.encounter?.stats.damage).toBe('120')
  expect(store.encounter?.stats.players[0]?.dps).toBeNull()
  expect(store.encounter?.stats.skills[0]?.dps).toBeNull()
  await store.seek(BigInt(at(10)))
  expect(store.encounter?.stats.dps).toBe(60)
  expect(store.encounter?.stats.skills[0]?.dps).toBe(30)
})

it('preserves a slow detail request, scroll and zoom while sampled playback reveals evidence', async () => {
  recording([0,4,6,12],12)
  const store = useCombatStore()
  const view = await open()
  await store.seek(BigInt(at(4)),true)
  const pending = Promise.withResolvers<HitDetail>()
  vi.mocked(combatClient.hit).mockReturnValue(pending.promise)
  await view.get('#tab-hit').trigger('click')
  const evidence = view.get('.evidence').element
  evidence.scrollTop=56
  const svg = view.get('.scatter svg')
  vi.spyOn(svg.element,'getBoundingClientRect').mockReturnValue(new DOMRect(0,0,400,300))
  await svg.trigger('wheel',{ clientX:400,deltaY:-500 })
  const axis = svg.findAll('text').at(-1)!.text()
  for (let n=0;n<4;n++) await store.advance(250000000n,true)
  const hit = detail('2')
  hit.stacks=[{name:'A',count:1,source:'2',destination:'3'}]
  hit.revisions.push({ ...hit.current, revision:2,tsNs:at(6) })
  pending.resolve(hit)
  await flushPromises()
  expect(store.detail?.current.hitId).toBe('2')
  expect(evidence.scrollTop).toBe(56)
  expect(svg.findAll('text').at(-1)!.text()).toBe(axis)
  expect(view.findAll('.history .line')).toHaveLength(1)
  expect(view.find('[data-destination]').exists()).toBe(false)
  await store.advance(1000000000n,true)
  expect(view.findAll('.history .line')).toHaveLength(2)
  expect(view.find('[data-destination]').exists()).toBe(true)
  expect(combatClient.hit).toHaveBeenCalledTimes(1)
})

it.each([false,true])('drops a missing actor on revision or encounter change (new fight %s)', async next => {
  recording([0,4,6],12)
  const view = await open()
  await view.get('#tab-hit').trigger('click')
  await view.get('.graph select').setValue('3')
  expect(view.findAll('[data-hit]')).toHaveLength(1)
  if (next) recording([30,31],35,35,'2',4)
  else recording([0,4],12,12,'2')
  await useCombatStore().refresh()
  await flushPromises()
  expect(view.get<HTMLSelectElement>('.graph select').element.value).toBe('')
  expect(view.findAll('[data-hit]')).toHaveLength(2)
  expect(view.find('.breakdown').exists()).toBe(true)
})

it('shows all observed players when the confirmed party is empty', async () => {
  const page = fight()
  page.stats!.ranking = []
  vi.mocked(combatClient.query).mockResolvedValue(page)
  const view = await open(false)
  expect(view.findAll('.ranking [data-player]')).toHaveLength(4)
  expect(view.find('[data-testid="party-only"]').exists()).toBe(false)
})

it('compares any two actors on the shared clock and never substitutes a missing actor in a range', async () => {
  recording([0, 12, 15, 17], 18)
  const view = await open()
  await view.get('[data-testid="compare"]').trigger('click')
  const inputs = () => view.findAll<HTMLSelectElement>('.comparison select')
  expect(inputs().map(el => el.element.value)).toEqual(['1', '2'])
  expect(inputs()[0]!.get<HTMLOptionElement>('option[value="2"]').element.disabled).toBe(true)
  await inputs()[0]!.setValue('4')
  const lines = () => view.findAll('[data-testid="dps-line"]').map(n => n.attributes('data-instance')).sort()
  await vi.waitFor(() => expect(lines()).toEqual(['2', '4']))
  const cells = (key: string) => view.findAll('[data-compare-row="' + key + '"] td').map(n => n.text())
  await useCombatStore().select({ startNs: at(12), endNs: at(18) })
  expect(cells('dps')).toEqual(['10', '10'])
  expect(cells('damage')).toEqual(['60', '60'])
  expect(cells('hits')).toEqual(['1', '1'])
  expect(cells('skill-9')).toEqual(['60', '60'])
  await useCombatStore().select({ startNs: at(12), endNs: at(17) })
  expect(inputs().map(el => el.element.value)).toEqual(['4', '2'])
  expect(cells('dps')).toEqual(['—', '12'])
  expect(cells('skill-9')).toEqual(['—', '60'])
  await vi.waitFor(() => expect(lines()).toEqual(['2']))
  await useCombatStore().select(null)
  expect(inputs().map(el => el.element.value)).toEqual(['4', '2'])
  await view.get('[data-testid="end-compare"]').trigger('click')
  expect(view.findAll('.ranking [data-player]')).toHaveLength(4)
  await vi.waitFor(() => expect(lines()).toEqual(['1', '2', '3']))
})

it('compares skills by id, preserves exact damage and separates missing values from zero', async () => {
  const page = fight()
  const [left, right] = page.stats!.players
  Object.assign(left!, { playerName: '同名', damage: '9007199254740993' })
  Object.assign(right!, { playerName: '同名', damage: '0' })
  page.stats!.skills = [
    { ...left!, skillId: '77', skillName: '火' }, { ...right!, skillId: '78', skillName: '火' },
  ]
  vi.mocked(combatClient.query).mockResolvedValue(page)
  const view = await open()
  await view.get('[data-testid="compare"]').trigger('click')
  const selected = view.findAll<HTMLSelectElement>('.comparison select').map(s => s.element.selectedOptions[0]!.text)
  expect(new Set(selected).size).toBe(2)
  const cells = (key: string) => view.findAll('[data-compare-row="' + key + '"] td').map(n => n.text())
  expect(cells('skill-77')).toEqual(['9,007,199,254,740,993', '—'])
  expect(cells('skill-78')).toEqual(['—', '0'])
  expect(cells('combo')).toEqual(['—', '—'])
  expect(view.get('.comparison-skills').text()).toContain('候選技能')
})

it('resets the comparison on a new encounter even when the player ids are reused', async () => {
  recording([0, 3], 12)
  const view = await open()
  await view.get('[data-testid="compare"]').trigger('click')
  recording([15, 17], 19, 19, '2')
  await useCombatStore().refresh()
  expect(view.find('.comparison').exists()).toBe(false)
  expect(view.findAll('.ranking [data-player]')).toHaveLength(2)
})

it('keeps the comparison chart summary independent from the hidden single-player filter', async () => {
  recording([0, 1, 2], 8)
  const view = await open()
  await view.get('.ranking [data-player="3"] .name').trigger('click')
  expect(view.get('.attribution').text()).toContain('命中 1')
  await view.get('[data-testid="compare"]').trigger('click')
  const left = view.get<HTMLSelectElement>('.comparison select')
  expect(left.element.value).toBe('3')
  await left.setValue('2')
  expect(view.get('.attribution').text()).toContain('全體 · 命中 3')
  await view.get('[data-testid="end-compare"]').trigger('click')
  expect(view.get('.attribution').text()).toContain('命中 1')
})
