import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { combatClient, type Page } from '../../combat/client'
import { at, sample } from '../../combat/__tests__/fixture'
import { useCombatStore } from '../combat'
import { useCoreStore } from '../core'

const next = { session: { process: '2', source: '1' } }
const range = { startNs: at(50), endNs: at(101) }

beforeEach(() => {
  setActivePinia(createPinia())
  vi.spyOn(combatClient, 'current').mockResolvedValue(sample())
  vi.spyOn(combatClient, 'query').mockImplementation(async q =>
    sample({ target: q.target, range: q.range ?? null }))
})
afterEach(() => vi.restoreAllMocks())

it('ignores a delayed page after source change and serializes reads', async () => {
  const store = useCombatStore()
  await store.refresh()
  const slow = Promise.withResolvers<Page>()
  vi.mocked(combatClient.query).mockReturnValueOnce(slow.promise)
  const reading = store.select(range)
  await vi.waitFor(() => expect(combatClient.query).toHaveBeenCalledTimes(2))
  vi.mocked(combatClient.current).mockResolvedValue(sample({ target: next }))
  const switching = store.refresh()
  await vi.waitFor(() => expect(store.page).toBeNull())
  expect(store.selection).toBeNull()
  expect(combatClient.query).toHaveBeenCalledTimes(2)
  slow.resolve(sample({ range }))
  await Promise.all([reading, switching])
  expect(store.page?.target).toEqual(next)
  expect(store.page?.range).toBeNull()
})

it('restarts a stale cursor on the first page and never appends another revision', async () => {
  const store = useCombatStore()
  const cursor = { target: sample().target, version: '1', range: null, offset: 2 }
  vi.mocked(combatClient.query)
    .mockResolvedValueOnce(sample({ rows: sample().rows.slice(0, 2), nextCursor: cursor }))
    .mockRejectedValueOnce('stale')
    .mockResolvedValueOnce(sample({ version: '2' }))
  await store.refresh()
  await store.nextPage()
  expect(combatClient.query).toHaveBeenNthCalledWith(2, expect.objectContaining({ cursor, version: '1' }))
  expect(store.page?.version).toBe('2')
  expect(store.page?.rows).toHaveLength(3)
})

it('selection updates every panel and clearing restores the entire interval', async () => {
  const store = useCombatStore()
  const original = sample()
  vi.mocked(combatClient.query).mockImplementation(async q => !q.range ? original : sample({
    range: q.range, total: 2, casts: 2, rows: original.rows.slice(1), trend: original.trend.slice(1),
    players: [{ instanceId: '5', casts: 2 }],
    skills: [{ casterInstanceId: '5', skillId: '8', casts: 2 }],
  }))
  function totals() {
    const p = store.page!
    return [p.rows.length, p.trend.reduce((sum, x) => sum + x.casts, 0), p.skills[0]?.casts, p.players[0]?.casts]
  }
  await store.refresh()
  await store.select(range)
  expect(totals()).toEqual([2, 2, 2, 2])
  await store.select(null)
  expect(totals()).toEqual([3, 3, 3, 3])
})

it('keeps an exact inclusive playhead independent of capture and clips selections', async () => {
  const store = useCombatStore()
  await store.refresh()
  await store.select(range)
  await store.seek(BigInt(at(60)))
  expect(store.page?.range).toEqual({ startNs: at(50), endNs: String(BigInt(at(60)) + 1n) })
  await store.seek(BigInt(at(20)))
  expect(store.selection).toBeNull()
  await store.lastThirty()
  expect(store.page?.range?.startNs).toBe(at(0))
  await store.seek(BigInt(at(80)))
  expect(store.page?.range?.startNs).toBe(at(50))
  await store.select(null)
  expect(store.page?.range).toEqual({ startNs: at(0), endNs: String(BigInt(at(80)) + 1n) })
  expect(store.page?.ended).toBe(false)
  await store.latest()
  expect(store.page?.range).toBeNull()
})

it('refreshes a final version after capture ends even without another fact', async () => {
  const store = useCombatStore()
  await store.refresh()
  const ended = sample({ ended: true, version: '2' })
  vi.mocked(combatClient.current).mockResolvedValue(ended)
  vi.mocked(combatClient.query).mockResolvedValue(ended)
  useCoreStore().captureEnded = true
  await vi.waitFor(() => expect(store.page?.ended).toBe(true))
  expect(store.page?.version).toBe('2')
})

it('slides the last 30 seconds all the way to the final source timestamp', async () => {
  const store = useCombatStore()
  await store.refresh()
  await store.lastThirty()
  const end = sample({ version: '2', ended: true, lastTsNs: at(120) })
  vi.mocked(combatClient.current).mockResolvedValue(end)
  vi.mocked(combatClient.query).mockImplementation(async q => ({ ...end, range: q.range ?? null }))
  await store.refresh()
  expect(store.page?.range).toEqual({ startNs: at(90), endNs: String(BigInt(at(120)) + 1n) })
})

it('merges repeated updates from the core, even when a status read is slow', async () => {
  const store = useCombatStore()
  const core = useCoreStore()
  const slow = Promise.withResolvers<Page>()
  vi.mocked(combatClient.current).mockReturnValueOnce(slow.promise)
  for (let i = 1; i <= 5; i++) {
    core.factsReceived = i
    await Promise.resolve()
  }
  expect(combatClient.current).toHaveBeenCalledTimes(1)
  slow.resolve(sample())
  await vi.waitFor(() => expect(store.page?.casts).toBe(3))
  expect(combatClient.current).toHaveBeenCalledTimes(2)
})

it('dismisses stale errors after a marker and ignores the old reply', async () => {
  const store = useCombatStore()
  await store.refresh()
  const slow = Promise.withResolvers<Page>()
  vi.mocked(combatClient.query).mockReturnValueOnce(slow.promise)
  const reading = store.select(range)
  await Promise.resolve()
  vi.mocked(combatClient.current).mockResolvedValue(sample({ target: next }))
  useCoreStore().combatFacts.acceptSourceStarted(2n, 1n)
  expect(store.page).toBeNull()
  expect(store.selection).toBeNull()
  slow.reject('notFound')
  await reading
  await vi.waitFor(() => expect(store.page?.target).toEqual(next))
  expect(store.failed).toBe(false)
})

it('rejects a late seek response after returning to latest', async () => {
  const store = useCombatStore()
  await store.refresh()
  const previous = Promise.withResolvers<Page>()
  const latest = Promise.withResolvers<Page>()
  vi.mocked(combatClient.query)
    .mockReturnValueOnce(previous.promise).mockReturnValueOnce(latest.promise)
  const seek = store.seek(BigInt(at(60)))
  await Promise.resolve()
  const following = store.latest()
  previous.resolve(sample({ range, casts: 1 }))
  await vi.waitFor(() => expect(combatClient.query).toHaveBeenCalledTimes(3))
  expect(store.page?.casts).toBe(3)
  latest.resolve(sample())
  await Promise.all([seek, following])
  expect(store.page?.range).toBeNull()
})

it('clamps evicted playheads and selections and queries the final valid range', async () => {
  const store = useCombatStore()
  await store.refresh()
  await store.seek(BigInt(at(20)))
  await store.select({ startNs: at(10), endNs: at(18) })
  for (const version of ['2', '3']) {
    const newer = sample({
      firstTsNs: at(50), version, ended: version === '3', completeness: 'incomplete',
    })
    vi.mocked(combatClient.current).mockResolvedValue(newer)
    vi.mocked(combatClient.query).mockImplementation(async q => {
      if (q.range && BigInt(q.range.startNs) > BigInt(q.range.endNs)) throw 'invalid'
      return { ...newer, range: q.range ?? null }
    })
    await store.refresh()
    expect(store.head).toBe(BigInt(at(50)))
    expect(store.selection).toBeNull()
    expect(store.page?.range).toEqual({ startNs: at(50), endNs: String(BigInt(at(50)) + 1n) })
    expect(store.page?.version).toBe(version)
    expect(store.failed).toBe(false)
  }
})

it('keeps a recent range through the maximum signed timestamp', async () => {
  const store = useCombatStore()
  const end = '9223372036854775807'
  vi.mocked(combatClient.query).mockImplementation(async q =>
    sample({ range: q.range ?? null, lastTsNs: end }))
  await store.refresh()
  await store.lastThirty()
  expect(store.page?.range?.endNs).toBe('9223372036854775808')
})
it('pins a settled battle by receipt order even when another opens at its end', async () => {
  const store = useCombatStore()
  const a = {firstTsNs: at(1), lastTsNs: at(5), firstIngestOrder:'1',lastIngestOrder:'2',
    idleEndNs:at(20),end:{reason:'idle' as const,tsNs:at(20)},hits:2}
  const b = {...a,firstIngestOrder:'3',firstTsNs:at(20),lastTsNs:at(21),end:null}
  const {target,version}=sample()
  vi.mocked(combatClient.query).mockImplementation(async q => sample({target,version,range:q.range ?? null,
    battles:[a,b],latestEncounter:{target,version,firstTsNs:b.firstTsNs,firstIngestOrder:'3'}}))
  const read = vi.spyOn(combatClient,'encounter').mockRejectedValue('notFound')
  await store.refresh()
  await store.jumpBattle(a)
  expect(read.mock.calls.at(-1)?.[0].firstIngestOrder).toBe('1')
})
