// @vitest-environment node
import { invoke } from '@tauri-apps/api/core'
import { beforeEach, expect, it, vi } from 'vitest'
import { combatClient, type Page, type SourceSummary } from '../client'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn<typeof invoke>() }))

beforeEach(() => {
  vi.mocked(invoke).mockReset()
})

const target = { session: { process: '18446744073709551615', source: '1' } }
const source: SourceSummary = {
  target, version: '2', region: 1, ended: true, completeness: 'unknown',
}

it('reads and updates the field history preference independently of queries', async () => {
  vi.mocked(invoke).mockResolvedValueOnce(false)
  expect(await combatClient.getFieldRecording()).toBe(false)
  expect(invoke).toHaveBeenLastCalledWith('combat_get_field_recording')
  for (const enabled of [true, false]) {
    await combatClient.setFieldRecording(enabled)
    expect(invoke).toHaveBeenLastCalledWith('combat_set_field_recording', { enabled })
  }
})

it('propagates field history read and persistence errors', async () => {
  vi.mocked(invoke).mockRejectedValueOnce('invalid').mockRejectedValueOnce('writeFailed')
  await expect(combatClient.getFieldRecording()).rejects.toBe('invalid')
  await expect(combatClient.setFieldRecording(true)).rejects.toBe('writeFailed')
})

it('keeps nanosecond bounds exact', async () => {
  const range = { startNs: '9007199254740993', endNs: '9007199254740994' }
  const request = { target, version: '2', range }
  const page: Page = {
    ...source, range, firstTsNs: range.startNs, lastTsNs: range.startNs,
    total: 1, synthetic: false, hasHits: false, hasEncounters: false, casts: 1, players: [], skills: [{ casterInstanceId: '7', skillId: '8', casts: 1 }],
    overview: { casts: [range.startNs], effects: [], healthObservations: [] },
    selectedMarks: { casts: [range.startNs], effects: [], healthObservations: [] },
    trend: [{ tsNs: range.startNs, events: 1, effects: 0, healthObservations: 0, casts: 1, localCasts: null }],
    rows: [{
      tsNs: range.startNs, ingestOrder: '0', kind: 'skillCast', casterInstanceId: '7',
      skillId: '8', targetInstanceId: null,
    }],
    nextCursor: null,
  }
  vi.mocked(invoke).mockResolvedValueOnce(source).mockResolvedValueOnce(page)
  expect(await combatClient.current()).toEqual(source)
  expect(invoke).toHaveBeenCalledWith('combat_current')
  const result = await combatClient.query(request)
  expect(invoke).toHaveBeenCalledWith('combat_query', { request })
  const row = result.rows[0]!
  expect(BigInt(row.tsNs)).toBe(9007199254740993n)
  expect(BigInt(result.range!.endNs) - BigInt(row.tsNs)).toBe(1n)
})

it('passes stale cursors through for a first-page refresh', async () => {
  const cursor = { target, version: '2', range: null, offset: 5 }
  vi.mocked(invoke).mockRejectedValueOnce('stale')
  await expect(combatClient.query({ target, cursor })).rejects.toBe('stale')
  expect(invoke).toHaveBeenCalledWith('combat_query', { request: { target, cursor } })
})

const selector = { target, version: '2', firstTsNs: '9007199254740993', firstIngestOrder: '8' }
const hitId = '18446744073709551615'
const current = {
  kind: 'hit' as const, hitId, tsNs: selector.firstTsNs, ingestOrder: '8', revision: 1,
  targetInstanceId: null, attackerInstanceId: null, damage: '100', shieldAbsorbed: null,
  estimated: false, countable: true, sourceKind: 0, sourceId: null, flags: [],
}

it('reads a versioned hit without narrowing the ID or accepting an unrelated reply', async () => {
  const detail = { target, version: '2', current, revisions: [current] }
  vi.mocked(invoke).mockResolvedValueOnce(detail)
    .mockResolvedValueOnce({ ...detail, version: '3' })
    .mockResolvedValueOnce({ ...detail, target: { session: { process: '3', source: '1' } } })
    .mockRejectedValueOnce('notFound')
  const read = () => combatClient.hit(target, hitId, '2')
  expect((await read()).current.tsNs).toBe('9007199254740993')
  expect(invoke).toHaveBeenCalledWith('combat_hit', { target, hitId, version: '2' })
  await expect(read()).rejects.toBe('stale')
  await expect(read()).rejects.toBe('stale')
  await expect(read()).rejects.toBe('notFound')
})

const cursor = { target, version: '2', range: null, encounter: selector, offset: 1 }
const metrics = {
  damage: '100', estimatedDamage: null, shieldAbsorbed: null, hits: 1, casts: 1, dps: 100,
  share: 1, critical: null, combo: null, followUp: null, strong: null,
}
const startNs = selector.firstTsNs
const endNs = '9007200254740993'
const evidence = { playerInstanceId: null, localInstanceId: null }
const first: Page = {
  ...source, encounter: selector, range: null, firstTsNs: startNs, lastTsNs: endNs,
  observedThroughNs: endNs, total: 2, synthetic: false, hasHits: true, hasEncounters: true, casts: 1,
  trend: [], players: [], skills: [], rows: [current], nextCursor: cursor,
  overview: { casts: [endNs], effects: [], healthObservations: [] }, selectedMarks: null,
  stats: { ...metrics, players: [], skills: [], unattributed: metrics, ranking: null },
  analysis: {
    startNs, endNs, durationNs: '1000000000', end: { reason: 'recordingEof' as const, tsNs: endNs },
    localInstanceId: null,
    points: [{ kind: 'hit' as const, tsNs: startNs, ingestOrder: '8', hitId, skillId: null, damage: '100', ...evidence }],
  },
}
const second: Page = {
  ...first, stats: undefined, nextCursor: null,
  rows: [{ kind: 'skillCast' as const, tsNs: endNs, ingestOrder: '9', casterInstanceId: '7', skillId: '2', targetInstanceId: null }],
  analysis: {
    ...first.analysis!,
    points: [{ kind: 'skillCast' as const, tsNs: endNs, ingestOrder: '9', casterInstanceId: '7', skillId: '2', ...evidence }],
  },
}

it('combines the full encounter across pages pinned to its first clock', async () => {
  vi.mocked(invoke).mockResolvedValueOnce(first).mockResolvedValueOnce(second)
  const result = await combatClient.encounter(selector)
  expect(result.points.map(p => p.tsNs)).toEqual([startNs, endNs])
  expect(result.stats.damage).toBe('100')
  expect(result.end?.reason).toBe('recordingEof')
  expect(invoke).toHaveBeenLastCalledWith('combat_query', {
    request: { target, version: '2', encounter: selector, range: null, limit: 512, cursor },
  })
})

it('rejects partial encounters if a page changes source, clock, scope or version', async () => {
  for (const mismatch of [
    { target: { session: { process: '9', source: '1' } } },
    { observedThroughNs: '4' }, { version: '4' }, { range: { startNs, endNs } },
    { encounter: { ...selector, firstIngestOrder: '1' } },
  ]) {
    vi.mocked(invoke).mockResolvedValueOnce(first).mockResolvedValueOnce({ ...second, ...mismatch })
    await expect(combatClient.encounter(selector)).rejects.toBe('stale')
  }
})

it('keeps ordered effect evidence across encounter pages, with targets only for direct hits', async () => {
  const event = { kind: 'effect', instanceId: '5', effectId: '73', casterInstanceId: '7', targetInstanceId: '9',
    tsNs: startNs, action: 1, stacks: 0, ingestOrder: '10' } as const
  const end = { ...event, tsNs: endNs, ingestOrder: '12', action: 3, stacks: null }
  const hit = { ...current, ingestOrder: '8', attackerInstanceId: '7', targetInstanceId: '9' }
  const point = { ...first.analysis!.points[0]!, playerInstanceId: '7' }
  vi.mocked(invoke)
    .mockResolvedValueOnce({ ...first, rows: [hit, event], analysis: { ...first.analysis, points: [point] } })
    .mockResolvedValueOnce({ ...second, rows: [{ ...hit, ingestOrder: '11', attackerInstanceId: '5' }, end],
      analysis: { ...second.analysis, points: [{ ...point, ingestOrder: '11' }] } })
  const result = await combatClient.encounter(selector)
  expect(result.effects).toEqual([event, end])
  expect(result.points).toMatchObject([{ directTargetInstanceId: '9' }, { directTargetInstanceId: null }])
})
