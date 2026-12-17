import type { Page, HitDetail, Metrics } from '../client'

export const first = 9007199254740993n
export const second = 1000000000n
export const at = (s: number) => String(first + BigInt(s) * second)

export function sample(changes: Partial<Page> = {}): Page {
  return {
    target: { session: { process: '1', source: '1' } },
    version: '1', region: 1, ended: false, completeness: 'unknown',
    range: null, firstTsNs: at(0), lastTsNs: at(100), total: 3, synthetic: false, hasHits: false, hasEncounters: !!changes.latestEncounter, casts: 3,
    overview: { casts: [at(0), at(50), at(100)], effects: [], healthObservations: [] },
    selectedMarks: null,
    trend: [0, 50, 100].map(t => ({ tsNs: at(t), events: 1, effects: 0, healthObservations: 0, casts: 1, localCasts: null })),
    players: [{ instanceId: '5', casts: 3 }],
    skills: [{ casterInstanceId: '5', skillId: '8', casts: 3 }],
    rows: [0, 50, 100].map((t, i) => ({
      tsNs: at(t), ingestOrder: String(i), kind: 'skillCast',
      casterInstanceId: '5', skillId: '8', targetInstanceId: null,
    })),
    nextCursor: null, ...changes,
  }
}

// A separate recording-mode window with no Configure. Only this window's
// query client sees the fixture. Nothing is submitted to a real source.
export function syntheticFight() {
  const { target, version } = sample()
  const encounter = { target, version, firstTsNs: at(0), firstIngestOrder: '1' }
  function metrics(amount: number, hits: number, casts: number): Metrics {
    return { damage: amount ? String(amount) : null, dps: amount ? amount / 2 : null, hits, casts,
      estimatedDamage: null, shieldAbsorbed: null, share: null, critical: null, combo: null, followUp: null, strong: null }
  }
  const players = [{ ...metrics(60, 1, 1), instanceId: '1' }, { ...metrics(40, 1, 0), instanceId: '2' }]
  const hits = players.map<HitDetail['current']>(({ instanceId, damage }, i) => ({
    tsNs: at(i), hitId: instanceId, ingestOrder: String(i * 2 + 1), revision: 1, kind: 'hit',
    attackerInstanceId: instanceId, targetInstanceId: null, damage, shieldAbsorbed: null,
    estimated: false, countable: true, sourceKind: 0, sourceId: '9', flags: [],
  }))
  const cast = { tsNs: at(0), ingestOrder: '2', kind: 'skillCast' as const,
    casterInstanceId: '1', targetInstanceId: null, skillId: '9' }
  const point = (h: HitDetail['current']) => ({ ...h, damage: h.damage!, skillId: '9',
    playerInstanceId: h.attackerInstanceId, localInstanceId: '1' })
  const snapshot: Page = sample({
    synthetic: true, ended: true, completeness: 'complete', latestEncounter: encounter, encounter,
    hasHits: true, casts: 1, lastTsNs: at(1), observedThroughNs: at(2), rows: [hits[0]!, cast, hits[1]!],
    overview: { casts: [at(0)], effects: [], healthObservations: [] },
    players: [{ instanceId: '1', casts: 1 }], skills: [{ casterInstanceId: '1', skillId: '9', casts: 1 }],
    trend: [{ tsNs: at(0), events: 3, casts: 1, localCasts: 1, effects: 0, healthObservations: 0 }],
    stats: { ...metrics(100, 2, 1), players, skills: players.map(p => ({ ...p, skillId: '9' })),
      ranking: null, unattributed: metrics(0, 0, 0) },
    analysis: { startNs: at(0), endNs: at(2), durationNs: '2000000000', localInstanceId: '1',
      end: { reason: 'recordingEof', tsNs: at(2) },
      points: [point(hits[0]!), { ...cast, playerInstanceId: '1', localInstanceId: '1' }, point(hits[1]!)] },
  })
  return { snapshot, hits }
}
