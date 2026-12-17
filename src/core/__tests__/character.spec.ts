import { create, type MessageInitShape } from '@bufbuild/protobuf'
import { describe, expect, it } from 'vitest'
import { EntityAction, EntityKind, FactSchema, Region, PartyRosterSchema } from '../../proto/gen/mmk_pb'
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

it('retires old players across 150 zones and keeps the arriving teammate', () => {
  const { overview, send, position, party } = observe()
  for (let generation = 1n; generation <= 150n; generation++) {
    const instanceId = generation + 1n
    send({ case: 'zone', value: { zoneGeneration: generation } })
    send({ case: 'entity', value: { ...player, instanceId, characterId: 'friend' } })
    position(generation, instanceId)
    send({ case: 'entity', value: local })
    position(generation)
    party({ case: 'snapshot', value: { characterIds: ['self', 'friend'] } }, generation)
    send({ case: 'characterPosition', value: { instanceId, zoneGeneration: generation, isTeammate: true, x: 3 } })
    expect(overview.members[0]?.x).toBe(3)
    expect(overview['players'].size).toBe(1)
  }
})
