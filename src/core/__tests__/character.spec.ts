import { serialize, deserialize } from '../../remote'
import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { describe, expect, it } from 'vitest'
import { InventoryDetails_Location as Location, NameKind, EntityAction, EntityKind, FactSchema, Region, PartyRosterSchema, PersonalProgressSchema } from '../../proto/gen/mmk_pb'
import { CharacterOverview } from '../character'

type Body = MessageInitShape<typeof FactSchema>['body']
const player = { action: EntityAction.UPSERT, kind: EntityKind.PLAYER, instanceId: 1n, characterId: 'self' }
const local = { ...player, isLocal: true }

function observe() {
  const overview = new CharacterOverview()
  const send = (body: Body, region = Region.TW, tsNs = 1n) =>
    overview.apply(create(FactSchema, { sourceGeneration: 1n, region, tsNs, body }))
  const position = (zoneGeneration?: bigint, instanceId = 1n, x = 0, time = 10n) =>
    send({ case: 'characterPosition', value: { instanceId, x, y: -1.5, zoneGeneration } }, Region.TW, time)
  const party = (change: MessageInitShape<typeof PartyRosterSchema>['change'], zoneGeneration = 5n, localCharacterId = 'self') =>
    send({ case: 'partyRoster', value: { change, zoneGeneration, localCharacterId } })
  const snapshot = (...characterIds: string[]) => party({ case: 'snapshot', value: { characterIds } })
  return { overview, send, position, party, snapshot }
}

describe('character observations', () => {
  it('requires a confirmed player and matches instance, region and exact zone in stream order', () => {
    const { overview, send, position } = observe()
    send({ case: 'entity', value: player })
    send({ case: 'entity', value: { ...local, kind: EntityKind.PET } })
    position(5n)
    expect(overview.confirmed).toBe(false)
    expect(overview.position).toBeUndefined()
    send({ case: 'zone', value: { zoneGeneration: 5n, zoneId: 11n } })
    send({ case: 'zone', value: { zoneGeneration: 6n, zoneId: 22n } })
    send({ case: 'entity', value: local })
    expect(overview.confirmed).toBe(true)
    position(5n)
    position(6n, 2n, 3)
    position(5n, 1n, Infinity)
    send({ case: 'characterPosition', value: { instanceId: 1n, x: 2 } }, Region.JP)
    send({ case: 'entity', value: { ...local, action: EntityAction.REMOVE } }, Region.JP)
    expect(overview.position).toMatchObject({ x: 0, y: -1.5, tsNs: 10n })
    expect(overview.zoneId).toBe(11n)
    position(undefined, 1n, 4, 0n)
    expect(overview.position).toMatchObject({ x: 4, tsNs: 0n })
    expect(overview.zoneId).toBeUndefined()
  })

  it('requires a scoped snapshot, handles duplicate deltas and retires invalid rosters', () => {
    const { overview, send, position, party, snapshot } = observe()
    send({ case: 'entity', value: local })
    position(5n)
    party({ case: 'added', value: 'friend' })
    expect(overview.partySize).toBeUndefined()
    snapshot()
    expect(overview.partySize).toBe(0)
    snapshot('self', 'a')
    expect(overview.partySize).toBe(2)
    party({ case: 'added', value: 'b' })
    party({ case: 'added', value: 'b' })
    party({ case: 'invalidated', value: {} }, 6n)
    party({ case: 'invalidated', value: {} }, 5n, 'other')
    expect(overview.partySize).toBe(3)
    party({ case: 'removed', value: 'a' })
    expect(overview.partySize).toBe(2)
    party({ case: 'invalidated', value: {} })
    party({ case: 'added', value: 'c' })
    expect(overview.partySize).toBeUndefined()
    snapshot('other')
    expect(overview.partySize).toBeUndefined()
    snapshot('self', 'a')
    party({ case: 'removed', value: 'self' })
    expect(overview.partySize).toBeUndefined()
  })

  it('separates re-entry to the same map, replacement and removal', () => {
    const { overview, send, position, snapshot } = observe()
    send({ case: 'zone', value: { zoneGeneration: 5n, zoneId: 11n } })
    send({ case: 'entity', value: local })
    position(5n)
    snapshot('self', 'friend')
    send({ case: 'zone', value: { zoneGeneration: 6n, zoneId: 11n } })
    expect(overview.partySize).toBe(2)
    position(6n)
    expect(overview.partySize).toBeUndefined()
    snapshot()
    expect(overview.partySize).toBeUndefined()
    send({ case: 'entity', value: { ...local, instanceId: 3n, characterId: 'new' } })
    expect(overview.position).toBeUndefined()
    position(5n)
    send({ case: 'entity', value: { ...local, action: EntityAction.REMOVE } })
    expect(overview.confirmed).toBe(true)
    expect(overview.position).toBeUndefined()
    send({ case: 'entity', value: { instanceId: 3n, action: EntityAction.REMOVE } })
    expect(overview.confirmed).toBe(false)
  })
})

it('preserves the same local snapshot on late scoped confirmation', () => {
  const { overview, send } = observe()
  send({ case: 'entity', value: local })
  send({ case: 'inventory', value: { instanceId: 1n, characterId: 'self', equipment: 4 } })
  const refresh = (accountId?: string) => overview.apply(create(FactSchema, {
    region: Region.TW, sourceZone: 1n, accountId, body: { case: 'entity', value: local },
  }))
  refresh('confirmed')
  expect(overview.inventory?.equipment).toBe(4)
  expect(overview.accountKnown).toBe(true)
  refresh('changed')
  expect(overview.inventory).toBeUndefined()
})

it('keeps personal inventory scoped to the confirmed character and source', () => {
  const { overview, send } = observe()
  send({ case: 'inventory', value: { instanceId: 1n, characterId: 'self', equipment: 4 } })
  expect(overview.inventory).toBeUndefined()
  send({ case: 'entity', value: local })
  expect(overview.inventory).toBeUndefined()
  send({ case: 'inventory', value: { instanceId: 1n, characterId: 'self', equipment: 4 } })
  expect(overview.inventory?.equipment).toBe(4)
  overview.apply(create(FactSchema, {region: Region.TW, accountId: 'different', body: {case: 'entity', value: local}}))
  expect(overview.inventory).toBeUndefined()
  send({case: 'entity', value: local})
  send({case: 'inventory',value:{ instanceId: 1n, characterId: 'self', equipment: 4 }})
  send({ case: 'entity', value: { ...local, characterId: 'another' } })
  expect(overview.inventory).toBeUndefined()
  send({ case: 'entity', value: local })
  expect(overview.inventory).toBeUndefined()
  send({ case: 'inventory', value: { instanceId: 1n, characterId: 'self', equipment: 2 } })
  overview.reset()
  expect(overview.inventory).toBeUndefined()
})

it('updates only the affected facility or shop and clears session chat',()=>{
 const {overview,send}=observe()
 send({case:'entity',value:local})
 const actor={instanceId:1n,characterId:'self'}
 send({case:'inventory',value:{...actor,sourceMs:4n,details:{weight:25,rows:[{sheet:12}]},progress:{shops:[{key:5n,count:1n}],work:[{count:2n},{count:3n}]}}})
 send({case:'inventory',value:{...actor,sourceMs:5n,facilityUpdate:2n,progress:{work:[]}}})
 send({case:'inventory',value:{...actor,sourceMs:6n,shopUpdate:true,progress:{shops:[{key:5n,count:8n}]}}})
 expect(overview.inventory?.progress?.work.map(r=>r.count)).toEqual([3n])
 expect(overview.inventory?.progress?.shops.map(r=>r.count)).toEqual([8n])
 send({case:'inventory',value:{...actor,guildLine:'test'}})
 send({case:'inventory',value:{...actor,instanceId:2n,guildLine:'other'}})
 expect(overview.guildLines).toHaveLength(1)
 expect(overview.inventoryMs).toBe(4n)
 expect(overview.inventory?.details?.weight).toBe(25)
 expect(overview.inventory?.details?.rows[0]?.sheet).toBe(12)
 overview.invalidate()
 expect(overview.inventoryMs).toBeUndefined()
 expect(overview.guildLines).toHaveLength(0)
})

it('maps confirmed members only and retires positions and local pins', () => {
  const { overview, send, position, snapshot, party } = observe()
  send({ case: 'entity', value: local })
  position(5n)
  overview.mark()
  snapshot('self', 'a', 'b')
  send({ case: 'entity', value: { ...player, instanceId: 2n, characterId: 'b' } })
  const move = (zoneGeneration: bigint, isTeammate?: boolean) =>
    send({ case: 'characterPosition', value: { instanceId: 2n, x: 12, y: 13, zoneGeneration, isTeammate } })
  move(4n, true)
  move(5n)
  expect(overview.members).toEqual([undefined, undefined])
  move(5n, true)
  expect(overview.members[1]).toMatchObject({ x: 12, y: 13 })
  party({ case: 'removed', value: 'b' })
  party({ case: 'added', value: 'b' })
  expect(overview.members).toEqual([undefined, undefined])
  expect(overview.pins).toHaveLength(1)
  position(6n)
  expect(overview.members).toEqual([])
  expect(overview.pins).toEqual([])
})

it('retains earlier teammate identities until the source is invalidated', () => {
  const { overview, send, position, snapshot } = observe()
  send({ case: 'entity', value: { ...player, instanceId: 2n, characterId: 'b' } })
  for (const expected of [true, false]) {
    send({ case: 'entity', value: local })
    position(5n)
    snapshot('self', 'b')
    send({ case: 'characterPosition', value: { instanceId: 2n, x: 1, y: 2, zoneGeneration: 5n, isTeammate: true } })
    expect(!!overview.members[0]).toBe(expected)
    overview.invalidate()
  }
})

it('remembers observed gates and resources across area visits only within a source', () => {
  const { overview, send, position } = observe()
  const visit = (zoneGeneration: bigint, zoneId: bigint) => {
    send({ case: 'zone', value: { zoneGeneration, zoneId } })
    send({ case: 'entity', value: local })
    position(zoneGeneration)
  }
  visit(1n, 10n)
  for (const kind of [1, 1, 2] as const)
    send({ case: 'mapSighting', value: { zoneGeneration: 1n, kind, sheetId: 2, x: 4, y: 6 } })
  expect(overview.sightings).toHaveLength(2)
  visit(2n, 20n)
  expect(overview.sightings).toEqual([])
  visit(3n, 10n)
  expect(overview.sightings).toHaveLength(2)
  overview.reset()
  visit(1n, 10n)
  expect(overview.sightings).toEqual([])
})

it.each([false, true])('retires old players across 150 zones and keeps the arriving teammate (replace local: %s)', replace => {
  const { overview, send, position, party } = observe()
  for (let generation = 1n; generation <= 150n; generation++) {
    const instanceId = generation + 1n
    send({ case: 'zone', value: { zoneGeneration: generation } })
    send({ case: 'entity', value: { ...player, instanceId, characterId: 'friend' } })
    position(generation, instanceId)
    const self = replace ? generation + 200n : 1n
    send({ case: 'entity', value: { ...local, instanceId: self } })
    position(generation, self)
    party({ case: 'snapshot', value: { characterIds: ['self', 'friend'] } }, generation)
    send({ case: 'characterPosition', value: { instanceId, zoneGeneration: generation, isTeammate: true, x: 3 } })
    expect(overview.members[0]?.x).toBe(3)
    expect(overview['players'].size).toBe(1)
  }
})

it('expires player identities with the zone cache even without local positions', () => {
  const { overview, send, position } = observe()
  for (let generation = 1n; generation <= 150n; generation++) {
    send({ case: 'zone', value: { zoneGeneration: generation } })
    send({ case: 'entity', value: { ...player, instanceId: generation + 1n, characterId: 'friend' } })
    position(generation, generation + 1n)
  }
  expect(overview['players'].size).toBe(128)
  expect(overview['players'].has(2n)).toBe(false)
  expect(overview['players'].has(151n)).toBe(true)
  expect(overview.members).toEqual([])
})

it('keeps a second connection’s earlier appearance until its own roster and position confirm it', () => {
  const { overview, send, position, party } = observe()
  send({ case: 'zone', value: { zoneGeneration: 1n } })
  send({ case: 'zone', value: { zoneGeneration: 2n } })
  send({ case: 'entity', value: { ...player, instanceId: 3n, characterId: 'friend' } })
  position(2n, 3n)
  send({ case: 'entity', value: local })
  position(1n)
  const roster = { case: 'snapshot' as const, value: { characterIds: ['self', 'friend'] } }
  const teammate = () => send({ case: 'characterPosition', value: { instanceId: 3n, zoneGeneration: 2n, isTeammate: true, x: 9 } })
  party(roster, 1n)
  teammate()
  expect(overview.members).toEqual([undefined])
  send({ case: 'entity', value: { ...local, instanceId: 2n } })
  position(2n, 2n)
  party(roster, 2n)
  position(2n, 3n)
  expect(overview.members).toEqual([undefined])
  teammate()
  expect(overview.members[0]?.x).toBe(9)
})

it('bounds player appearances without zone facts and preserves a confirmed teammate under churn', () => {
  const { overview, send, position, snapshot } = observe()
  send({ case: 'entity', value: local })
  position(5n)
  snapshot('self', 'friend')
  send({ case: 'entity', value: { ...player, instanceId: 2n, characterId: 'friend' } })
  const teammate = (x: number) => send({ case: 'characterPosition', value: { instanceId: 2n, zoneGeneration: 5n, isTeammate: true, x } })
  teammate(1)
  for (let instanceId = 3n; instanceId <= 4200n; instanceId++)
    send({ case: 'entity', value: { ...player, instanceId, characterId: 'other' } })
  expect(overview['players'].size).toBeLessThanOrEqual(4096)
  teammate(2)
  expect(overview.members[0]?.x).toBe(2)
})

it('keeps the active party when other connections fill the zone cache', () => {
  const { overview, send, position, snapshot } = observe()
  send({ case: 'zone', value: { zoneGeneration: 5n } })
  send({ case: 'entity', value: local })
  position(5n)
  snapshot('self', 'friend')
  send({ case: 'entity', value: { ...player, instanceId: 2n, characterId: 'friend' } })
  position(5n, 2n)
  for (let generation = 6n; generation <= 140n; generation++)
    send({ case: 'zone', value: { zoneGeneration: generation } })
  send({ case: 'characterPosition', value: { instanceId: 2n, zoneGeneration: 5n, isTeammate: true, x: 7 } })
  expect(overview.members[0]?.x).toBe(7)
})

it('tracks the visible party across stamped arrivals and retirements on an earlier connection', () => {
  const { overview, send, position, snapshot } = observe()
  const entity = (instanceId: bigint, characterId: string, action = EntityAction.UPSERT) =>
    overview.apply(create(FactSchema, { region: Region.TW, sourceGeneration: 1n, sourceZone: 5n, body: {
      case: 'entity', value: { ...player, action, instanceId, characterId, isLocal: instanceId === 1n },
    } }))
  const teammate = (instanceId: bigint) => send({ case: 'characterPosition', value: {
    instanceId, zoneGeneration: 5n, isTeammate: true, x: Number(instanceId),
  } })
  send({ case: 'zone', value: { zoneGeneration: 5n } })
  entity(1n, 'self')
  position(5n)
  snapshot('self', 'first', 'second')
  entity(2n, 'first')
  teammate(2n)
  expect(overview.members[0]?.x).toBe(2)
  send({ case: 'zone', value: { zoneGeneration: 6n } })
  entity(2n, 'first', EntityAction.REMOVE)
  entity(3n, 'second')
  teammate(3n)
  expect(overview.members.map(m => m?.x)).toEqual([undefined, 3])
})

it('drops a stale marker when the same instance reports another generation', () => {
  const { overview, send, position, snapshot } = observe()
  send({ case: 'entity', value: local })
  position(5n)
  snapshot('self', 'friend')
  send({ case: 'entity', value: { ...player, instanceId: 2n, characterId: 'friend' } })
  send({ case: 'characterPosition', value: { instanceId: 2n, zoneGeneration: 5n, isTeammate: true, x: 9 } })
  expect(overview.members[0]?.x).toBe(9)
  position(6n, 2n)
  expect(overview.members).toEqual([undefined])
})

it('uses quest instance identity, requires a baseline and never revives a removed quest on update', () => {
  const { overview, send } = observe()
  const actor = { instanceId: 1n, characterId: 'self', sourceMs: 4n }
  const row = { key: 9n, questInstance: 2n, count: 3n, claimed: false, partTimeId: 12, acceptedMs: 0n }
  const add = { ...actor, questUpdate: { change: { case: 'add' as const, value: row } } }
  send({ case: 'entity', value: local })
  send({ case: 'inventory', value: add })
  expect(overview.inventory).toBeUndefined()
  const base = { ...actor, progress: { questsReady: true, quests: [{ ...row, questInstance: 1n }], daily: [{ key: 9n }] } }
  send({ case: 'inventory', value: base })
  for (let i = 0; i < 2; i++) send({ case: 'inventory', value: add })
  const update = { ...actor, sourceMs: 6n,
    questUpdate: { change: { case: 'update' as const, value: { ...row, count: 7n, acceptedMs: 1700000000000n } } } }
  send({ case: 'inventory', value: update })
  const remove = { ...actor, sourceMs: 6n, questUpdate: { change: { case: 'remove' as const, value: 2n } } }
  for (const ignored of [{ sourceMs: 5n }, { characterId: 'other' }, { instanceId: 2n }])
    send({ case: 'inventory', value: { ...remove, ...ignored } })
  expect(overview.inventory?.progress).toMatchObject({
    daily: [{ key: 9n }], quests: [{ count: 3n, acceptedMs: 0n }, { count: 7n, partTimeId: 12, acceptedMs: 1700000000000n }],
  })
  send({ case: 'inventory', value: remove })
  send({ case: 'inventory', value: update })
  expect(overview.inventory?.progress?.quests).toMatchObject([{ questInstance: 1n }])
  send({ case: 'inventory', value: { ...base, sourceMs: 8n, progress: {} } })
  send({ case: 'inventory', value: { ...add, sourceMs: 9n } })
  expect(overview.inventory?.progress?.quests).toEqual([])
})

it('ignores a late quest add after a newer claim for an unknown instance', () => {
  const { overview, send } = observe()
  send({ case: 'entity', value: local })
  const actor = { instanceId: 1n, characterId: 'self' }
  const row = { key: 9n, questInstance: 2n }
  send({ case: 'inventory', value: { ...actor, sourceMs: 1n, progress: { questsReady: true } } })
  send({ case: 'inventory', value: { ...actor, sourceMs: 3n,
    questUpdate: { change: { case: 'update', value: { ...row, claimed: true } } } } })
  send({ case: 'inventory', value: { ...actor, sourceMs: 2n,
    questUpdate: { change: { case: 'add', value: { ...row, claimed: false } } } } })
  expect(overview.inventory?.progress?.quests).toEqual([])
})

describe('weekly job reset', () => {
  const old = 1700000000000n
  const now = old - 2067n
  const next = old + 604800000n
  const actor = { instanceId: 1n, characterId: 'self' }
  const change = { ...actor, sourceMs: now, jobResetUpdate: true, progress: { jobReset: next } }
  const quest = { key: 8n, questInstance: 4n, claimed: false, acceptedMs: now - 20n }
  const full = { ...actor, sourceMs: now, gold: 2n, progress: {
    jobReset: old, questsReady: true, quests: [quest], dailyReset: old, weekly: [{ key: 5n }],
  } }
  it.each([true, false])('orders full snapshots within a millisecond independently of job reset presence (%s)', known => {
    const { overview, send } = observe()
    const t = now * 1000000n
    const jobReset = known ? old : undefined
    const snapshot = (offset: bigint, gold: bigint, reset?: bigint) => {
      send({ case: 'inventory', value: { ...full, gold, details: { weight: Number(gold) },
        progress: { ...full.progress, jobReset: reset, daily: [{ key: gold }] },
      } }, Region.TW, t + offset)
    }
    send({ case: 'entity', value: local }, Region.TW, t)
    snapshot(1n, 1n, old)
    snapshot(4n, 4n, jobReset)
    send({ case: 'inventory', value: { ...actor, sourceMs: now, questUpdate: {
      change: { case: 'update', value: { ...quest, claimed: true } },
    } } }, Region.TW, t + 4n)
    snapshot(2n, 2n, old + 1n)
    expect(overview.inventory?.progress?.jobReset).toBe(jobReset)
    expect(overview.inventory).toMatchObject({ gold: 4n, details: { weight: 4 }, progress: {
      daily: [{ key: 4n }], quests: [{ ...quest, claimed: true }],
    } })
    expect([...overview.updatedMissions]).toEqual(['quests/4'])
    expect(serialize(overview)).not.toContain(String(t + 4n))
    snapshot(4n, 5n, old + 2n)
    expect(overview.inventory).toMatchObject({ gold: 5n, details: { weight: 5 }, progress: {
      daily: [{ key: 5n }], jobReset: old + 2n, quests: [quest],
    } })
    expect(overview.updatedMissions.size).toBe(0)
    send({ case: 'entity', value: { ...local, action: EntityAction.REMOVE } }, Region.TW, t + 5n)
    send({ case: 'entity', value: local }, Region.TW, t + 6n)
    snapshot(1n, 7n, old)
    expect(overview.inventory?.gold).toBe(7n)
  })
  it.each([1n, 1000000n])('orders full snapshots and weekly announcements separately from other fields (%s ns)', step => {
    const { overview, send } = observe()
    const t = 1700000000000000000n + 10n * step
    const a = 1700000002067n, b = a + 100n, week = 604800000n
    const apply = (offset: bigint, jobReset: bigint, gold?: bigint) => {
      const ts = t + offset * step
      send({ case: 'inventory', value: { ...actor, sourceMs: ts / 1000000n, gold,
        jobResetUpdate: gold === undefined, progress: gold === undefined ? { jobReset } : {
          jobReset, questsReady: true, quests: [{ ...quest, claimed: gold === 2n }], daily: [{ key: gold }],
        }, details: gold === undefined ? undefined : { weight: Number(gold) },
      } }, Region.TW, ts)
    }
    send({ case: 'entity', value: local }, Region.TW, t)
    apply(0n, a, 1n)
    apply(3n, a)
    apply(2n, b, 2n)
    expect(overview.inventory).toMatchObject({ gold: 2n, details: { weight: 2 }, progress: {
      quests: [{ ...quest, claimed: true }], daily: [{ key: 2n }], jobReset: a,
    } })
    apply(2n, a + week)
    expect(overview.inventory?.progress?.jobReset).toBe(a)
    apply(4n, a + week)
    expect(overview.inventory).toMatchObject({ gold: 2n, details: { weight: 2 }, progress: {
      quests: [{ ...quest, claimed: true }], daily: [{ key: 2n }], jobReset: a + week,
    } })
    apply(4n, b, 3n)
    apply(4n, b + week)
    expect(overview.inventory).toMatchObject({ gold: 3n, progress: { jobReset: b + week } })
    apply(5n, a, 4n)
    apply(6n, a + week)
    expect(overview.inventory).toMatchObject({ gold: 4n, progress: { jobReset: a + week } })
    // An earlier-dated snapshot on a new appearance gets a new cursor.
    send({ case: 'entity', value: { ...local, instanceId: 2n } }, Region.TW, t)
    const fresh = { ...actor, instanceId: 2n, sourceMs: t / 1000000n }
    send({ case: 'inventory', value: { ...fresh, progress: { jobReset: b } } }, Region.TW, t)
    apply(7n, a + week)
    expect(overview.inventory?.progress?.jobReset).toBe(b)
    send({ case: 'inventory', value: { ...fresh, jobResetUpdate: true, progress: { jobReset: b + week } } }, Region.TW, t)
    expect(overview.inventory?.progress?.jobReset).toBe(b + week)
  })
  it.each([1n, 1000000n])('accepts a late weekly reset without rolling back newer rows (%s ns)', step => {
    const { overview, send } = observe()
    const t = now * 1000000n
    const late = t + 2n * step, later = t + 4n * step
    const owner = { ...actor, sourceMs: later / 1000000n }
    send({ case: 'entity', value: local }, Region.TW, t)
    send({ case: 'inventory', value: { ...full, details: {} } }, Region.TW, t)
    send({ case: 'inventory', value: { ...owner, questUpdate: {
      change: { case: 'update', value: { ...quest, claimed: true } },
    } } }, Region.TW, later)
    send({ case: 'inventory', value: { ...owner, missionUpdate: true, progress: { daily: [{ key: 3n }] } } }, Region.TW, later)
    send({ case: 'inventory', value: { ...owner, shopUpdate: true, progress: { shops: [{ key: 4n }] } } }, Region.TW, later)
    send({ case: 'inventory', value: { ...owner, facilityUpdate: 5n, progress: { work: [{ key: 6n }] } } }, Region.TW, later)
    send({ case: 'inventory', value: { ...owner, itemUpdate: { change: { case: 'weight', value: 8 } } } }, Region.TW, later)
    send({ case: 'inventory', value: { ...change, sourceMs: late / 1000000n } }, Region.TW, late)
    expect(overview.inventory).toMatchObject({ sourceMs: owner.sourceMs, details: { weight: 8 }, progress: {
      quests: [{ ...quest, claimed: true }], daily: [{ key: 3n }], shops: [{ key: 4n }], work: [{ key: 6n }], jobReset: next,
    } })
    expect(overview.inventoryMs).toBe(now)
  })
  it('applies a fresher schedule from a full snapshot that predates newer inventory changes', () => {
    const { overview, send } = observe()
    const t = now * 1000000n
    send({ case: 'entity', value: local }, Region.TW, t)
    send({ case: 'inventory', value: full }, Region.TW, t)
    send({ case: 'inventory', value: { ...actor, sourceMs: now + 4n, missionUpdate: true,
      progress: { daily: [{ key: 8n }] } } }, Region.TW, t + 4000000n)
    send({ case: 'inventory', value: { ...full, sourceMs: now + 2n, gold: 7n,
      progress: { jobReset: old + 100n } } }, Region.TW, t + 2000000n)
    expect(overview.inventory).toMatchObject({ gold: 2n, progress: { daily: [{ key: 8n }], jobReset: old + 100n } })
    expect(overview.inventoryMs).toBe(now)
  })
  it('merges an early rollover and same-instant quest updates without replacing each other', () => {
    const { overview, send } = observe()
    send({ case: 'entity', value: local })
    send({ case: 'inventory', value: full })
    send({ case: 'inventory', value: change })
    send({ case: 'inventory', value: { ...actor, sourceMs: now, questUpdate: {
      change: { case: 'update', value: { ...quest, claimed: true } },
    } } })
    send({ case: 'inventory', value: change })
    expect(overview.inventory).toMatchObject({ gold: 2n, progress: {
      ...full.progress, quests: [{ ...quest, claimed: true }], jobReset: next,
    } })
    expect([...overview.updatedMissions]).toEqual(['quests/4'])
    expect(overview.missionCycles?.daily.deadline).toBe(old)
    expect(deserialize(serialize(overview)).snapshot.progress.jobReset).toBe(next)
  })
  it.each([[1n, true], [59999n, true], [60000n, false], [60001n, false], [518400000n, false]] as const)(
    'limits early rollover to the final display minute (%s ms), without chaining', (gap, accepted) => {
      const { overview, send } = observe()
      const sourceMs = old - gap
      send({ case: 'entity', value: local })
      send({ case: 'inventory', value: { ...full, sourceMs } })
      if (gap > 1n) {
        send({ case: 'inventory', value: { ...change, sourceMs, progress: { jobReset: next - 1n } } })
        expect(overview.inventory?.progress?.jobReset).toBe(old)
      }
      send({ case: 'inventory', value: { ...change, sourceMs } })
      send({ case: 'inventory', value: { ...change, sourceMs, progress: { jobReset: next + 604800000n } } })
      expect(overview.inventory?.progress?.jobReset).toBe(accepted ? next : old)
    })
  it('rejects implausible snapshots and accepts a later observed reset within a week', () => {
    for (const jobReset of [0n, now - 604800001n, now + 604800001n, 4102444800000n]) {
      const { overview, send } = observe()
      send({ case: 'entity', value: local })
      send({ case: 'inventory', value: { ...full, progress: { jobReset } } })
      expect(overview.inventory?.progress?.jobReset).toBeUndefined()
      send({ case: 'inventory', value: { ...change, progress: { jobReset: old } } })
      expect(overview.inventory?.progress?.jobReset).toBe(old)
    }
  })
  it('orders by source time including same-ms changes and keeps this private cursor local', () => {
    const { overview, send } = observe()
    const first = now * 1000000n
    send({ case: 'entity', value: local })
    send({ case: 'inventory', value: full }, Region.TW, first)
    send({ case: 'inventory', value: { ...change, progress: { jobReset: old } } }, Region.TW, first + 3n)
    send({ case: 'inventory', value: change }, Region.TW, first + 2n)
    expect(overview.inventory?.progress?.jobReset).toBe(old)
    send({ case: 'inventory', value: change }, Region.TW, first + 3n)
    send({ case: 'inventory', value: full }, Region.TW, first + 2n)
    expect(overview.inventory?.progress?.jobReset).toBe(next)
    expect(serialize(overview)).not.toContain(String(first + 3n))
  })
  it('requires a current snapshot and rejects stale, malformed, and foreign changes', () => {
    const { overview, send } = observe()
    send({ case: 'entity', value: local })
    send({ case: 'inventory', value: change })
    expect(overview.inventory).toBeUndefined()
    send({ case: 'inventory', value: full })
    send({ case: 'inventory', value: change }, Region.JP)
    for (const patch of [{ sourceMs: now - 1n }, { characterId: 'other' }, { instanceId: 2n },
      { liveCapture: true }, ...[0n, undefined, -1n, 4102444800000n, next + 1n]
        .map(jobReset => ({ progress: { jobReset } }))]) {
      send({ case: 'inventory', value: { ...change, ...patch } })
      expect(overview.inventory).toMatchObject(full)
    }
    send({ case: 'inventory', value: change })
    send({ case: 'inventory', value: { ...change, sourceMs: now + 1n, progress: { jobReset: old } } })
    expect(overview.inventory?.progress?.jobReset).toBe(next)
    send({ case: 'inventory', value: { ...full, sourceMs: now + 2n, progress: {} } })
    expect(overview.inventory?.progress?.jobReset).toBeUndefined()
    send({ case: 'inventory', value: change })
    expect(overview.inventory?.progress?.jobReset).toBeUndefined()
    send({ case: 'entity', value: { ...local, action: EntityAction.REMOVE } })
    send({ case: 'inventory', value: change })
    expect(overview.inventory).toBeUndefined()
  })
})

it('merges only confirmed mission updates, keeping inventory, shop and work intact', () => {
  const { overview, send } = observe()
  const actor = { instanceId: 1n, characterId: 'self' }
  const change = { ...actor, missionUpdate: true, sourceMs: 5n,
    progress: { daily: [{ key: -1n, count: 4n, claimed: true }] } }
  send({ case: 'entity', value: local })
  send({ case: 'inventory', value: change })
  expect(overview.inventory).toBeUndefined()
  send({ case: 'inventory', value: { ...actor, sourceMs: 4n, gold: 123n, progress: {
    daily: [{ key: 8n }, { key: -1n, count: 3n, claimed: false }],
    weekly: [{ key: -1n, count: 2n }], shops: [{ key: 2n }], work: [{ key: 9n }],
    dailyReset: 40n, accountReset: 41n,
  } } })
  for (let n = 0; n < 2; n++) send({ case: 'inventory', value: change })
  const reset = { ...change, sourceMs: 6n, progress: { dailyReset: 50n } }
  send({ case: 'inventory', value: reset })
  send({ case: 'inventory', value: { ...reset, progress: { weekly: [{ key: 6n, count: 1n, claimed: false }] } } })
  for (const ignored of [{ sourceMs: 3n }, { characterId: 'other' }, { instanceId: 2n }])
    send({ case: 'inventory', value: { ...reset, ...ignored, progress: { accountReset: 23n } } })
  expect(overview.inventory).toMatchObject({ sourceMs: 6n, gold: 123n, progress: {
    daily: [{ key: 8n }, { key: -1n, count: 4n, claimed: true }],
    weekly: [{ key: -1n, count: 2n }, { key: 6n, count: 1n, claimed: false }],
    dailyReset: 50n, accountReset: 41n, shops: [{ key: 2n }], work: [{ key: 9n }],
  } })
  expect(overview.inventoryMs).toBe(4n)
  send({ case: 'inventory', value: { ...actor, sourceMs: 4n, progress: {
    daily: [{ key: -1n, count: 3n, claimed: false }],
  } } })
  expect(overview.inventory?.progress?.daily[1]?.claimed).toBe(true)
  expect([...overview.updatedMissions]).toEqual(['daily/-1', 'weekly/6'])
  send({ case: 'inventory', value: { ...actor, sourceMs: 7n, progress: {} } })
  expect(overview.updatedMissions.size).toBe(0)
  overview.reset()
  send({ case: 'entity', value: local })
  send({ case: 'inventory', value: change })
  expect(overview.inventory).toBeUndefined()
})

it('merges only current item changes by stack, retaining wallet, missions and the original snapshot time', () => {
  const { overview, send } = observe()
  const actor = { instanceId: 1n, characterId: 'self' }
  const row = { rowKey: 3n, sheet: 99, kind: NameKind.ITEM, location: Location.BAG, quantity: 4n }
  const change = { ...actor, sourceMs: 6n, itemUpdate: { change: { case: 'row' as const, value: row } } }
  send({ case: 'entity', value: local })
  send({ case: 'inventory', value: change })
  expect(overview.inventory).toBeUndefined()
  const full = { ...actor, sourceMs: 4n, stacks: 2, progress: { daily: [{key: 8n}] },
    details: { rows: [{ ...row, rowKey: 2n }, { ...row, quantity: 7n }], wallet: { guildCoins: 9n } } }
  send({ case: 'inventory', value: full })
  for (let n = 0; n < 2; n++) send({ case: 'inventory', value: change })
  const remove = { ...actor, sourceMs: 7n, itemUpdate: { change: { case: 'remove' as const, value: 2n } } }
  send({ case: 'inventory', value: { ...remove, instanceId: 2n } })
  send({ case: 'inventory', value: { ...remove, sourceMs: 5n } })
  expect(overview.inventory?.details?.rows.map(r => r.quantity)).toEqual([4n, 4n])
  for (let n = 0; n < 2; n++) send({ case: 'inventory', value: remove })
  send({ case: 'inventory', value: { ...actor, sourceMs: 8n, itemUpdate: {
    change: { case: 'row', value: { ...row, rowKey: 5n, location: Location.SHARED, quantity: 9007199254740993n } },
  } } })
  send({ case: 'inventory', value: { ...actor, sourceMs: 8n, itemUpdate: {change: {case: 'weight', value: 0}} } })
  expect(overview.inventory?.details?.rows.map(r => r.quantity)).toEqual([4n, 9007199254740993n])
  expect(overview.inventory).toMatchObject({ stacks: 1, sharedStacks: 1, details: { weight: 0, wallet: {guildCoins: 9n} } })
  expect(overview.inventory?.progress?.daily[0]?.key).toBe(8n)
  expect(overview.inventoryMs).toBe(4n)
  expect(overview.updatedItems).toEqual(new Set([3n, 5n]))
  send({ case: 'inventory', value: { ...full, sourceMs: 9n } })
  expect(overview.updatedItems.size).toBe(0)
  expect(overview.inventory?.stacks).toBe(2)
  send({ case: 'inventory', value: { ...actor, sourceMs: 11n,
    itemUpdate: { change: { case: 'remove', value: 8n } } } })
  send({ case: 'inventory', value: { ...actor, sourceMs: 10n,
    itemUpdate: { change: { case: 'row', value: { ...row, rowKey: 8n } } } } })
  expect(overview.inventory?.stacks).toBe(2)
  expect(overview.inventoryMs).toBe(9n)
  expect(overview.updatedItems.size).toBe(0)
})

it('preserves update markers across the shared character view without publishing the account', () => {
  const update = deserialize(serialize({ character: {
    updatedItems: new Set([9007199254740993n]), updatedMissions: new Set(['daily/7']), account: 'private',
  } })).character
  expect(update.account).toBeUndefined()
  expect(update.updatedItems).toEqual(new Set([9007199254740993n]))
  expect(update.updatedMissions).toEqual(new Set(['daily/7']))
})

it('can reset a shared character after two consecutive inventory refreshes', () => {
  const { overview, send } = observe()
  const shared = new CharacterOverview()
  const actor = { instanceId: 1n, characterId: 'self' }
  send({ case: 'entity', value: local })
  send({ case: 'inventory', value: { ...actor, details: { rows: [] } } })
  for (const quantity of [8n, 2n]) {
    send({ case: 'inventory', value: { ...actor, itemUpdate: { change: { case: 'row', value: {
      rowKey: 77n, kind: NameKind.ITEM, location: Location.BAG, sheet: 4, quantity,
    } } } } })
    shared.reset()
    Object.assign(shared, deserialize(serialize({ character: overview })).character)
    expect(shared.inventory?.details?.rows[0]?.quantity).toEqual(quantity)
    expect(shared.updatedItems.has(77n)).toBe(true)
  }
  shared.reset()
  expect(shared.inventory).toBeUndefined()
  expect(shared.updatedItems.size).toBe(0)
})

it('keeps upgrades on slots across swaps, removals and updates while empty, until a new snapshot', () => {
  const { overview, send } = observe()
  const actor = { instanceId: 1n, characterId: 'self' }
  const slot = 101
  const row = { rowKey: 22n, sheet: 99, slot, kind: NameKind.EQUIPMENT, location: Location.WORN, quantity: 1n }
  const wear = (sourceMs: bigint) => send({ case: 'inventory', value: { ...actor, sourceMs,
    itemUpdate: { change: { case: 'row', value: row } } } })
  const enhance = (count: number, sourceMs: bigint, instanceId = 1n) => send({ case: 'inventory',
    value: { ...actor, sourceMs, instanceId, itemUpdate: { change: { case: 'enhancement', value: { slot, count } } } } })
  send({ case: 'entity', value: local })
  send({ case: 'inventory', value: { ...actor, sourceMs: 2n, details: { enhancements: [{slot, count: 5}] } } })
  wear(3n)
  expect(overview.inventory?.equipped).toBe(1)
  expect(overview.inventory?.details?.rows[0]?.enhancement).toBe(5)
  enhance(6, 4n)
  enhance(2, 3n)
  enhance(7, 5n, 2n)
  expect(overview.inventory?.details?.rows[0]?.enhancement).toBe(6)
  send({ case: 'inventory', value: { ...actor, sourceMs: 5n, itemUpdate: { change: { case: 'remove', value: 22n } } } })
  expect(overview.inventory?.equipped).toBe(0)
  expect(overview.updatedItems.size).toBe(0)
  enhance(0, 6n)
  expect(overview.inventory?.details?.rows).toHaveLength(0)
  wear(6n)
  expect(overview.inventory?.details?.rows[0]?.enhancement).toBe(0)
  send({ case: 'inventory', value: { ...actor, sourceMs: 7n, equipped: 1, details: { rows: [{ ...row, sheet: 98 }] } } })
  enhance(8, 8n)
  expect(overview.updatedItems).toEqual(new Set([22n]))
  expect(overview.itemUpdateMs).toBe(8n)
  wear(9n)
  expect(overview.inventory?.details?.rows).toMatchObject([{sheet: 99, enhancement: 8}])
  send({ case: 'inventory', value: { ...actor, sourceMs: 10n, details: {} } })
  wear(11n)
  expect(overview.inventory?.details?.rows[0]?.enhancement).toBeUndefined()
})

it('replaces each supplied balance once without clearing unrelated fields or changing the snapshot time', () => {
  const { overview, send } = observe()
  const actor = { instanceId: 1n, characterId: 'self' }
  const change = { ...actor, sourceMs: 6n, itemUpdate: { change: { case: 'wallet' as const,
    value: { gold: { free: 0n }, deca: { paid: 5n }, guildCoins: 0n, raids: [{ code: 2, amount: 0n }, { code: 3, amount: 9n }] },
  } } }
  send({ case: 'entity', value: local })
  send({ case: 'inventory', value: change })
  expect(overview.inventory).toBeUndefined()
  const full = { ...actor, sourceMs: 4n, gold: 17n, details: { weight: 3, wallet: {
    gold: { paid: 7n, free: 10n }, deca: { free: 1n }, guildCoins: 4n, redSouls: 9007199254740993n,
    raids: [{ code: 1, amount: 4n }, { code: 2, amount: 8n }],
  } } }
  send({ case: 'inventory', value: full })
  for (let n = 0; n < 2; n++) send({ case: 'inventory', value: change })
  for (const [sourceMs, instanceId] of [[5n, 1n], [7n, 2n]] as const)
    send({ case: 'inventory', value: { ...actor, sourceMs, instanceId,
      itemUpdate: { change: { case: 'wallet', value: { gold: { paid: 10n } } } } } })
  expect(overview.inventory).toMatchObject({ gold: 7n, sourceMs: 6n, details: { weight: 3, wallet: {
    gold: { paid: 7n, free: 0n }, deca: { paid: 5n, free: 1n }, guildCoins: 0n, redSouls: 9007199254740993n,
    raids: [{ code: 1, amount: 4n }, { code: 2, amount: 0n }, { code: 3, amount: 9n }],
  } } })
  expect(overview.inventoryMs).toBe(4n)
  expect(overview.walletUpdateMs).toBe(6n)
  expect(overview.itemUpdateMs).toBeUndefined()
  send({ case: 'inventory', value: { ...full, sourceMs: 9n } })
  expect(overview.walletUpdateMs).toBeUndefined()
  expect(overview.inventory?.gold).toBe(17n)
})

it('accepts absolute shop changes only after the local snapshot and discards stale or foreign rows', () => {
  const { overview, send } = observe()
  const actor = { instanceId: 1n, characterId: 'self' }
  const change = { ...actor, shopUpdate: true, sourceMs: 5n,
    progress: { shops: [{ key: -1n, count: 4n, timeRaw: 500n }] } }
  send({ case: 'entity', value: local })
  send({ case: 'inventory', value: change })
  expect(overview.inventory).toBeUndefined()
  send({ case: 'inventory', value: { ...actor, sourceMs: 4n, progress: { shops: [{ key: 2n }] } } })
  for (const override of [{ instanceId: 2n }, { characterId: 'other' }, { sourceMs: 3n }])
    send({ case: 'inventory', value: { ...change, ...override } })
  send({ case: 'inventory', value: change }, Region.JP)
  overview.apply(create(FactSchema, { region: Region.TW, accountId: 'other', body: { case: 'inventory', value: change } }))
  expect(overview.inventory?.progress?.shops).toHaveLength(1)
  send({ case: 'inventory', value: change })
  send({ case: 'inventory', value: change })
  expect(overview.inventory?.progress?.shops).toHaveLength(2)
  expect(overview.inventory?.progress?.shops[0]).toMatchObject({ key: -1n, count: 4n, timeRaw: 500n })
  send({ case: 'entity', value: { ...local, instanceId: 2n } })
  expect(overview.inventory).toBeUndefined()
})

describe('mission cycles', () => {
  const reset = 1700000000000n
  const day = 86400000n
  const old = { key: 1n, count: 9n, claimed: true }
  const fresh = { key: 2n, count: 1n, claimed: false }
  function start(deadline?: bigint) {
    const { overview, send } = observe()
    const apply = (sourceMs: bigint, progress: MessageInitShape<typeof PersonalProgressSchema>, missionUpdate = true) =>
      send({ case: 'inventory', value: { instanceId: 1n, characterId: 'self', sourceMs, progress, missionUpdate } },
        Region.TW, sourceMs * 1000000n)
    send({ case: 'entity', value: local })
    apply(reset - 10n, { dailyReset: deadline, accountReset: reset, daily: [old], weekly: [old] }, false)
    return { apply, overview, send }
  }

  it('keeps both new lists arriving in order in the same millisecond as their deadlines', () => {
    const { apply, overview } = start(reset)
    apply(reset, { daily: [fresh], weekly: [fresh] })
    apply(reset + 1n, { dailyReset: reset + day })
    const changed = { key: 1n, count: 0n, claimed: false }
    apply(reset + 1n, { daily: [changed] })
    apply(reset + 1n, { accountReset: reset + 7n * day })
    apply(reset + 1n, { weekly: [changed] })
    expect(overview.inventory?.progress).toMatchObject({ daily: [changed], weekly: [changed] })
    expect([...overview.updatedMissions]).toEqual(['daily/1', 'weekly/1'])
  })

  it('never adopts a repeated backward deadline or restores older rows after it', () => {
    const { apply, overview } = start(reset)
    apply(reset - 5n, { dailyReset: reset + 100n })
    for (let i = 0; i < 2; i++) apply(reset - 4n, { dailyReset: reset, daily: [old] })
    expect(overview.inventory?.progress?.daily).toEqual([])
    apply(reset - 3n, { dailyReset: reset + 100n, daily: [fresh] })
    expect(overview.inventory?.progress?.daily).toMatchObject([fresh])
  })

  it('retires counts, claims and markers on an early new deadline only for that cycle', () => {
    const { apply, overview } = start(reset)
    apply(reset - 4n, { daily: [fresh], weekly: [fresh] })
    apply(reset - 3n, { dailyReset: reset + 100n })
    expect(overview.inventory?.progress?.daily).toEqual([])
    expect(overview.inventory?.progress?.weekly).toMatchObject([old, fresh])
    expect([...overview.updatedMissions]).toEqual(['weekly/2'])
  })

  it.each([['daily', 'dailyReset', day], ['weekly', 'accountReset', 7n * day]] as const)(
    'confirms only %s rows strictly after a known prior boundary on the next consecutive reset',
    (period, time, span) => {
      const { apply, overview } = start(reset)
      apply(reset, { [period]: [old] })
      apply(reset + 1n, { [period]: [fresh] })
      expect(overview.inventory?.progress?.[period]).toEqual([])
      expect(overview.updatedMissions.size).toBe(0)
      const shared = serialize(overview)
      expect(shared).not.toContain('pendingMissions')
      expect(shared).not.toContain('"key":{"$big":"2"}')
      apply(reset + 1n, { [period]: [{ ...fresh, claimed: true }] })
      apply(reset + 1n, { [time]: reset + span })
      expect(overview.inventory?.progress?.[period]).toMatchObject([{ ...fresh, claimed: true }])
      apply(reset + 1n, { [time]: reset + span, [period]: [fresh, old] })
      apply(reset, { [period]: [{ ...fresh, count: 8n }] })
      expect(overview.inventory?.progress?.[period]).toMatchObject([fresh, old])
      expect([...overview.updatedMissions]).toEqual([period + '/2', period + '/1'])
      apply(reset + 1n, { [time]: reset + span, [period]: [old] }, false)
      expect(overview.inventory?.progress?.[period]).toMatchObject([old])
      expect(overview.updatedMissions.size).toBe(0)
    })

  it.each([undefined, reset - 10n, reset + day, 0n])(
    'does not grant an unverified previous deadline %s a new cycle', deadline => {
      const { apply, overview } = start(deadline)
      apply(reset + 1n, { daily: [fresh] })
      apply(reset + 2n, { dailyReset: reset + day })
      expect(overview.inventory?.progress?.daily).toEqual([])
      expect(overview.updatedMissions.size).toBe(0)
    })

  it('discards prior rows after contradictory deadlines, gaps, new snapshots or loss of self', () => {
    for (const reason of ['rollback', 'expired', 'gap', 'nonconsecutive', 'snapshot', 'loss', 'region']) {
      const { apply, overview, send } = start(reset)
      if (reason === 'rollback') apply(reset - 4n, { dailyReset: reset - 2n })
      apply(reset + 1n, { daily: [fresh] })
      if (reason === 'expired') apply(reset + 1n, { dailyReset: reset })
      if (reason === 'snapshot') apply(reset + 1n, { daily: [old] }, false)
      if (reason === 'loss' || reason === 'region') {
        if (reason === 'loss') send({ case: 'entity', value: { ...local, action: EntityAction.REMOVE } })
        else overview.reset()
        send({ case: 'entity', value: local })
        apply(reset + 1n, { daily: [fresh] })
        expect(overview.inventory).toBeUndefined()
        apply(reset + 1n, {}, false)
      }
      const at = reason === 'gap' ? reset + day : reset + 2n
      const next = reason === 'gap' ? reset + 2n * day : reason === 'nonconsecutive' ? reset + 99n : reset + day
      apply(at, { dailyReset: next })
      expect(overview.inventory?.progress?.daily, reason).toEqual([])
      expect(overview.updatedMissions.size).toBe(0)
      apply(at, { daily: [old] })
      expect(overview.inventory?.progress?.daily).toMatchObject([old])
    }
  })
})

it('revokes only the unreadable shop domain until a new full snapshot', () => {
  const { overview, send } = observe()
  send({ case: 'entity', value: local })
  const t = 1797804000000n
  function push(at: bigint, progress: MessageInitShape<typeof PersonalProgressSchema>, shopUpdate = true) {
    send({ case: 'inventory', value: {
      characterId: 'self', instanceId: 1n, sourceMs: at, progress, shopUpdate,
      details: shopUpdate ? undefined : {},
    } }, Region.TW, at * 1000000n)
  }
  const shops = [{ key: -1n, count: 3n, timeRaw: t }]
  const full = { purchasesComplete: true, manualTabsComplete: true, manualTabs: [1], shops }
  push(t, full, false)
  push(t + 1n, { manualTabsComplete: true, manualTabs: [9] })
  push(t + 2n, { manualTabsComplete: true, manualTabs: [9] })
  expect(overview.inventory?.progress?.manualTabs).toEqual([1, 9])
  push(t + 3n, { manualTabsComplete: false })
  push(t + 4n, { manualTabsComplete: true, manualTabs: [2] })
  expect(overview.inventory?.progress).toMatchObject({ manualTabsComplete: false, purchasesComplete: true, shops })
  push(t + 5n, { purchasesComplete: true, shops: [...shops, ...shops] })
  expect(overview.inventory?.progress).toMatchObject({ purchasesComplete: false, shops })
  push(t + 6n, { purchasesComplete: true, shops: [{ key: -1n, count: 4n, timeRaw: t + 8n }] })
  expect(overview.inventory?.progress).toMatchObject({ purchasesComplete: false, shops: [{ count: 4n }] })
  push(t + 7n, full, false)
  expect(overview.inventory?.progress).toMatchObject(full)
  push(t + 8n, { shops: [{ key: 2n }] })
  expect(overview.inventory?.progress?.purchasesComplete).toBe(false)
  push(t + 9n, full, false)
  push(t + 10n, { manualTabsComplete: true, manualTabs: [] })
  expect(overview.inventory?.progress?.manualTabsComplete).toBe(false)
  overview.invalidate()
  expect(overview.inventory).toBeUndefined()
})

it('orders shop replacements and invalidations against full snapshots down to nanoseconds', () => {
  const { overview, send } = observe()
  send({ case: 'entity', value: local })
  const sourceMs = 1797804000000n
  const owner = { instanceId: 1n, characterId: 'self', sourceMs }
  const row = { key: -1n, timeRaw: sourceMs, count: 3n }
  const full = (ns: bigint) => send({ case: 'inventory', value: { ...owner, details: {}, gold: ns,
    progress: { purchasesComplete: true, manualTabsComplete: true, shops: [row] },
  } }, Region.TW, sourceMs * 1000000n + ns)
  const delta = (ns: bigint, progress: MessageInitShape<typeof PersonalProgressSchema>) =>
    send({ case: 'inventory', value: { ...owner, shopUpdate: true, progress } }, Region.TW, sourceMs * 1000000n + ns)
  full(1n)
  delta(3n, { purchasesComplete: true, shops: [{ ...row, count: 18n }] })
  delta(4n, { manualTabsComplete: true, manualTabs: [5] })
  full(2n)
  expect(overview.inventory).toMatchObject({ gold: 2n, progress: { shops: [{ count: 18n }], manualTabs: [5] } })
  delta(1n, { shops: [row] })
  expect(overview.inventory?.progress).toMatchObject({ shops: [{ count: 18n }], purchasesComplete: false })
  delta(8n, { manualTabsComplete: false })
  full(6n)
  expect(overview.inventory?.progress).toMatchObject({ manualTabsComplete: false, purchasesComplete: false })
  send({ case: 'inventory', value: { ...owner, details: {} } }, Region.TW, sourceMs * 1000000n + 6n)
  full(7n)
  expect(overview.inventory?.progress?.purchasesComplete).not.toBe(true)
  expect(overview.inventory?.progress?.manualTabsComplete).not.toBe(true)
  full(9n)
  expect(overview.inventory?.progress).toMatchObject({ manualTabsComplete: true, purchasesComplete: true })
})

describe('independent shop and inventory observations', () => {
  const time = 1797804000000n
  const row = { key: 5n, count: 1n, timeRaw: time }
  const progress = { purchasesComplete: true, manualTabsComplete: true, shops: [row] }
  const full = { details: { weight: 1 }, progress }
  const item = { itemUpdate: { change: { case: 'weight' as const, value: 8 } } }
  function initial() {
    const { overview, send } = observe()
    const push = (ms: bigint, patch: object) => send({ case: 'inventory', value: {
      instanceId: 1n, characterId: 'self', sourceMs: time + ms, ...patch,
    } }, Region.TW, (time + ms) * 1000000n)
    send({ case: 'entity', value: local })
    push(1n, full)
    return { overview, push, send }
  }

  it('retains newer manual invalidation when inventory and a full snapshot arrive late', () => {
    const { overview, push } = initial()
    push(4n, { shopUpdate: true, progress: { manualTabsComplete: false } })
    push(2n, item)
    expect(overview.inventory?.details?.weight).toBe(8)
    push(3n, { ...full, details: { weight: 9 } })
    expect(overview.inventory).toMatchObject({ details: { weight: 9 }, progress: { manualTabsComplete: false } })
  })

  it('orders an invalidation by fact time even when the payload clock is wrong', () => {
    const { overview, push } = initial()
    push(4n, { shopUpdate: true, sourceMs: time, progress: { purchasesComplete: false } })
    push(3n, full)
    expect(overview.inventory?.progress?.purchasesComplete).toBe(false)
    push(5n, full)
    expect(overview.inventory?.progress?.purchasesComplete).toBe(true)
  })

  it.each(['product', 'manual', 'full'])('accepts a fresh %s observation behind an unrelated inventory change', kind => {
    const { overview, push } = initial()
    push(5n, item)
    const shops = [{ ...row, count: 2n }]
    const manualTabs = [9]
    if (kind === 'full') push(2n, { ...full, progress: { ...progress, shops, manualTabs } })
    else push(2n, { shopUpdate: true, progress: kind === 'product'
      ? { purchasesComplete: true, shops } : { manualTabsComplete: true, manualTabs } })
    expect(overview.inventory).toMatchObject({ details: { weight: 8 }, sourceMs: time + 5n,
      progress: { manualTabsComplete: true, purchasesComplete: true,
        shops: kind === 'manual' ? [row] : shops, manualTabs: kind === 'product' ? [] : manualTabs } })
  })

  it('retires estimates while keeping history when another connection enters a zone first', () => {
    const { overview, send, push } = initial()
    send({ case: 'zone', value: { zoneGeneration: 2n, zoneId: 3n } }, Region.TW, (time + 2n) * 1000000n)
    expect(overview.inventory?.progress).toMatchObject({ purchasesComplete: false, shops: [row] })
    push(3n, full)
    expect(overview.inventory?.progress?.purchasesComplete).toBe(false)
    send({ case: 'entity', value: { ...local, instanceId: 2n } })
    push(4n, { ...full, instanceId: 2n })
    expect(overview.inventory?.progress).toMatchObject({ shops: [row], purchasesComplete: false })
  })

  describe.each(['sourceZone', 'personalZone'] as const)('without a Zone, %s', stamp => {
    const owner = { instanceId: 1n, characterId: 'self' }
    const changed = { details: { weight: 77 }, progress: { ...progress, shops: [{ ...row, count: 18n }] } }
    const inventory = (visit: bigint, ms: bigint, patch: object) => create(FactSchema, {
      region: Region.TW, [stamp]: visit, tsNs: (time + ms) * 1000000n,
      body: { case: 'inventory', value: { ...owner, sourceMs: time + ms, ...patch } },
    })

    it.each([
      ['full', changed],
      ['product', { shopUpdate: true, progress: { purchasesComplete: true, shops: changed.progress.shops } }],
      ['manual', { shopUpdate: true, progress: { manualTabsComplete: true, manualTabs: [1] } }],
      ['invalidation', { shopUpdate: true, progress: { purchasesComplete: false } }],
    ] as const)('ignores an unpaired %s before advancing clocks', (_, patch) => {
      const { overview, push } = initial()
      overview.apply(inventory(55n, 3n, patch))
      expect(overview.inventory).toMatchObject(full)
      expect(overview.missionSourceMs).toBe(time + 1n)
      const localFull = { ...full, details: { weight: 2 }, progress: { ...progress, shops: [{ ...row, count: 2n }] } }
      push(2n, localFull)
      expect(overview.inventory).toMatchObject(localFull)
      expect(overview.missionSourceMs).toBe(time + 2n)
    })

    it('retains the matching owner’s history and bag without granting estimates', () => {
      const { overview } = observe()
      overview.apply(create(FactSchema, {
        region: Region.TW, [stamp]: 55n, body: { case: 'entity', value: local },
      }))
      overview.apply(inventory(55n, 1n, full))
      overview.apply(inventory(56n, 3n, changed))
      expect(overview.inventory).toMatchObject({ details: full.details,
        progress: { shops: [row], purchasesComplete: false, manualTabsComplete: false } })
      expect(overview.missionSourceMs).toBe(time + 1n)
      expect(overview.guildVisit).toBeUndefined()
    })
  })

  it.each(['source only', 'opaque', 'decimal'])('requires a new owner stamp after the first Zone (%s)', mode => {
    const { overview, send } = observe()
    const who = { instanceId: 1n, characterId: mode === 'source only' ? '11' : mode === 'opaque' ? 'self' : '1.1' }
    const source = { region: Region.TW, sourceGeneration: 1n, sourceZone: 5n,
      personalZone: mode === 'source only' ? undefined : 5n }
    const owner = create(FactSchema, { ...source, body: { case: 'entity', value: { ...local, ...who } } })
    const inventory = (ms: bigint, patch: object) => overview.apply(create(FactSchema, {
      ...source, tsNs: ms * 1000000n, body: { case: 'inventory', value: { ...who, sourceMs: ms, ...patch } },
    }))
    overview.apply(owner)
    inventory(time, full)
    expect(overview.inventory?.details?.weight).toBe(1)
    send({ case: 'zone', value: { zoneGeneration: 5n } })
    inventory(time + 1n, { shopUpdate: true, progress: { shops: [{ ...row, count: 9n }] } })
    inventory(time + 2n, { shopUpdate: true, progress: { manualTabsComplete: true, manualTabs: [3] } })
    inventory(time + 3n, item)
    expect(overview.inventory?.progress?.shops).toEqual([expect.objectContaining(row)])
    expect(overview.inventory?.details?.weight).toBe(1)
    expect(overview.missionSourceMs).toBe(time)
    inventory(time + 4n, { ...full, details: { weight: 7 } })
    expect(overview.inventory?.details?.weight).toBe(1)
    expect(overview.inventory?.progress?.purchasesComplete).toBe(false)
    expect(overview.missionSourceMs).toBe(time)
    overview.apply(owner)
    inventory(time + 4n, { ...full, details: { weight: 7 } })
    expect(overview.inventory?.details?.weight).toBe(7)
    expect(overview.inventory?.progress?.purchasesComplete).toBe(true)
  })

  it.each(['sourceZone', 'personalZone'] as const)('requires both identity and full evidence for a new %s', stamp => {
    const { overview, send } = observe()
    const zone = (z: bigint) => send({ case: 'zone', value: { zoneGeneration: z, zoneId: 1n } })
    const publish = (z: bigint, body: Body, conflict = false) => overview.apply(create(FactSchema, {
      region: Region.TW, tsNs: time * 1000000n, body, [stamp]: z,
      ...(conflict ? { sourceZone: z, personalZone: z - 1n } : {}),
    }))
    const owner: Body = { case: 'entity', value: local }
    const base: Body = { case: 'inventory', value: { ...full, instanceId: 1n, characterId: 'self', sourceMs: time } }
    const estimated = () => overview.inventory?.progress?.purchasesComplete
    zone(1n)
    publish(1n, owner)
    publish(1n, base)
    expect(estimated()).toBe(true)
    zone(1n)
    expect(estimated()).toBe(true)
    for (const z of [2n, 3n]) {
      zone(z)
      expect(estimated()).toBe(false)
      publish(z, base)
      expect(estimated()).not.toBe(true)
      publish(z, owner)
      expect(estimated()).not.toBe(true)
      publish(z, base, true)
      expect(estimated()).not.toBe(true)
      publish(z, base)
      expect(estimated()).toBe(true)
      zone(z - 1n)
      publish(z - 1n, { case: 'entity', value: { ...local, instanceId: 9n } })
      publish(z - 1n, base)
      expect(estimated()).toBe(true)
    }
  })
})
