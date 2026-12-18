import { InventoryDetails_Location as Location, NameKind, type InventorySnapshot, type Wallet, MapSighting_Kind, type MapSighting, type PersonalProgress_Entry, EntityAction, EntityKind, type Fact, type PartyRoster, Region } from '../proto/gen/mmk_pb'

// Mission counts and reward flags are absolute. Preserve row order and allow resets.
function mergeMissions(rows: PersonalProgress_Entry[], changes: PersonalProgress_Entry[]) {
  if (!changes.length) return rows
  const byKey = new Map(rows.map(row => [row.key, row]))
  for (const row of changes) byKey.set(row.key, row)
  return [...byKey.values()]
}

function mergeBalances(current: Wallet, update: Wallet): Wallet {
  const next = { ...current }
  for (const key of ['gold', 'deca', 'weca', 'mCash'] as const) {
    const pair = update[key]
    if (pair) next[key] = {
      ...pair,
      free: pair.free ?? current[key]?.free,
      paid: pair.paid ?? current[key]?.paid,
    }
  }
  for (const key of [
    'shopPoints', 'packagePoints', 'guildCoins', 'silverCoins', 'deepPasses', 'catTokens',
    'renewalTickets', 'monsterTokens', 'heartTokens', 'redSouls', 'blueSouls', 'yellowSouls', 'sagaCoins',
  ] as const) {
    if (update[key] !== undefined) next[key] = update[key]
  }
  if (update.raids.length) {
    const byCode = new Map(current.raids.map(row => [row.code, row]))
    for (const row of update.raids) byCode.set(row.code, row)
    next.raids = [...byCode.values()]
  }
  return next
}

interface Observation {
  x: number
  y: number
  tsNs: bigint
  zoneGeneration?: bigint
}

// A zone may belong to another connection. Keep recent entries by generation
// until the local position tells us which one to use.
const MAX_ZONES = 128
// Appearances can also arrive without any zone or local position.
const MAX_PLAYERS = 4096

/** Consumes facts in arrival order after process and source filtering. */
export class CharacterOverview {
  region?: Region
  ended = false
  private account?: string
  guildSession = 0
  guildVisit?: bigint
  guildLines: { ms: bigint, text: string }[] = []
  sourceMs=0n
  inventoryMs?: bigint
  itemUpdateMs?: bigint
  walletUpdateMs?: bigint
  updatedItems = new Set<bigint>()
  updatedMissions = new Set<string>()
  private snapshot?: InventorySnapshot
  get inventory() {
    return this.characterId && this.snapshot?.characterId === this.characterId ? this.snapshot : undefined
  }
  power?: import("../proto/gen/mmk_pb").AppearancePower
  accountKnown = false
  position?: Observation
  titleKeys: string[] = []
  zoneId?: bigint
  partySize?: number

  private readonly players = new Map<bigint, { id: string, generation?: bigint }>()
  private latestZone?: bigint
  // The local instance may be replaced before its next position arrives.
  private lastLocalZone?: bigint
  private readonly seen = new Map<bigint, Observation>()
  members: (Observation | undefined)[] = []
  pins: Observation[] = []
  private readonly places = new Map<bigint, Map<string, MapSighting>>()
  sightings: MapSighting[] = []

  private recordPlace(point: MapSighting) {
    const { zoneGeneration, sheetId, kind, x, y } = point
    const area = this.zones.get(zoneGeneration)
    if (!area || !sheetId || !Number.isFinite(x) || !Number.isFinite(y) ||
        (kind !== MapSighting_Kind.MOON_GATE && kind !== MapSighting_Kind.GATHERABLE)) return
    const places = this.places.get(area) ?? new Map<string, MapSighting>()
    const key = [kind, sheetId, x, y].join('/')
    if (places.has(key)) return
    if (places.size >= 512) {
      const first = [...places].find(([,p]) => p.kind === MapSighting_Kind.GATHERABLE)
      if (!first) return
      places.delete(first[0])
    }
    places.set(key, point)
    this.places.set(area, places)
    if (this.places.size > MAX_ZONES) {
      const oldest = this.places.keys().next().value
      if (oldest !== undefined) this.places.delete(oldest)
    }
    if (this.zoneId === area) this.sightings = [...places.values()]
  }

  mark() {
    if (this.position?.zoneGeneration && this.pins.length < 32)
      this.pins = [...this.pins, this.position]
  }

  private retirePlayers(generation: bigint) {
    for (const [instance, player] of this.players) {
      if (player.generation === generation) this.players.delete(instance)
    }
  }

  private refreshMembers() {
    const byPlayer = new Map<string, Observation>()
    for (const [instance, point] of this.seen) {
      const id = this.players.get(instance)?.id
      if (id) byPlayer.set(id, point)
    }
    this.members = [...(this.roster ?? [])].filter(id => id !== this.characterId).map(id => byPlayer.get(id))
  }

  private readonly zones = new Map<bigint, bigint | undefined>()
  private instanceId?: bigint
  private characterId?: string
  private roster?: Set<string>

  get confirmed() {
    return this.instanceId !== undefined
  }

  reset() {
    this.ended = false
    this.invalidate()
  }

  // A reset or loss can retire observations without reopening an ended source.
  invalidate() {
    this.sourceMs=0n
    this.region = undefined
    this.snapshot = undefined
    this.players.clear()
    this.latestZone = undefined
    this.lastLocalZone = undefined
    this.places.clear()
    this.zones.clear()
    this.clearPlayer()
  }

  private clearPlayer() {
    this.sightings = []
    this.pins = []
    this.inventoryMs = undefined
    this.itemUpdateMs = undefined
    this.walletUpdateMs = undefined
    this.updatedItems = new Set()
    this.updatedMissions = new Set()
    this.guildSession++
    this.guildVisit = undefined
    this.guildLines = []
    this.account = undefined
    this.snapshot = undefined
    this.instanceId = undefined
    this.characterId = undefined
    this.power = undefined
    this.accountKnown = false
    this.position = undefined
    this.titleKeys = []
    this.zoneId = undefined
    this.clearRoster()
  }

  private applyItem(v: InventorySnapshot) {
    const old = this.snapshot, details = old?.details
    const change = v.itemUpdate?.change
    if (!old || !details || v.sourceMs < old.sourceMs || !change?.case) return
    if (change.case === 'wallet') {
      if (!details.wallet) return
      const wallet = mergeBalances(details.wallet, change.value)
      const pair = wallet.gold
      const gold = pair?.free != null && pair.paid != null ? pair.free + pair.paid : old.gold
      this.snapshot = { ...old, gold, sourceMs: v.sourceMs, details: { ...details, wallet } }
      this.walletUpdateMs = v.sourceMs
      return
    }
    if (change.case === 'enhancement') {
      const { slot, count } = change.value
      const enhancements = [...details.enhancements.filter(e => e.slot !== slot), change.value]
      const rows = details.rows.map(row => {
        if (row.location !== Location.WORN || row.slot !== slot) return row
        this.updatedItems = new Set(this.updatedItems).add(row.rowKey)
        return { ...row, enhancement: count }
      })
      this.snapshot = { ...old, sourceMs: v.sourceMs, details: { ...details, enhancements, rows } }
      this.itemUpdateMs = v.sourceMs
      return
    }
    if (change.case !== 'row' && change.case !== 'remove') {
      if (Number.isFinite(change.value) && change.value >= 0) {
        this.snapshot = { ...old, sourceMs: v.sourceMs, details: { ...details, [change.case]: change.value } }
        this.itemUpdateMs = v.sourceMs
      }
      return
    }
    const incoming = change.case === 'row' ? change.value : undefined
    const row = incoming?.location === Location.WORN
      ? { ...incoming, enhancement: details.enhancements.find(e => e.slot === incoming.slot)?.count }
      : incoming
    const key = change.case === 'row' ? change.value.rowKey : change.value
    if (!key) return
    const rows = details.rows.slice()
    const index = rows.findIndex(r => r.rowKey === key)
    const updated = new Set(this.updatedItems)
    if (row) {
      if (index < 0) rows.push(row)
      else rows[index] = row
      updated.add(key)
    } else {
      if (index < 0) {
        // An earlier add can still arrive late after an unmatched removal.
        this.snapshot = { ...old, sourceMs: v.sourceMs }
        return
      }
      rows.splice(index, 1)
      updated.delete(key)
    }
    this.updatedItems = updated
    this.itemUpdateMs = v.sourceMs
    const count = (kind: NameKind, location: Location) =>
      rows.filter(r => r.kind === kind && r.location === location).length
    this.snapshot = {
      ...old, sourceMs: v.sourceMs, details: { ...details, rows },
      stacks: count(NameKind.ITEM, Location.BAG),
      sharedStacks: count(NameKind.ITEM, Location.SHARED),
      personalStacks: count(NameKind.ITEM, Location.PERSONAL),
      equipped: count(NameKind.EQUIPMENT, Location.WORN),
      equipment: count(NameKind.EQUIPMENT, Location.BAG),
      stored: count(NameKind.EQUIPMENT, Location.SHARED) + count(NameKind.EQUIPMENT, Location.PERSONAL),
    }
  }

  private clearRoster() {
    this.members = []
    this.seen.clear()
    this.roster = undefined
    this.partySize = undefined
  }

  apply({ body, region, tsNs, accountId, sourceZone }: Fact) {
    if (this.ended || (region !== Region.TW && region !== Region.JP)) return
    if (this.region !== undefined && region !== this.region) {
      this.guildVisit = undefined
      return
    }
    if (body.case === 'zone' || (this.guildVisit !== undefined && this.guildVisit === sourceZone &&
        body.case !== 'inventory' && accountId !== this.account)) this.guildVisit = undefined
    this.region ??= region
    if(tsNs/1000000n>this.sourceMs)this.sourceMs=tsNs/1000000n
    switch (body.case) {
      case 'inventory':
        if (this.confirmed && this.instanceId === body.value.instanceId && accountId === this.account && this.characterId === body.value.characterId) {
          const v=body.value
          if(v.guildLine!==undefined){
            this.guildLines=[...this.guildLines.slice(-99),{ms:v.sourceMs,text:v.guildLine}]
            break
          }
          if (v.itemUpdate) {
            this.applyItem(v)
          } else if (v.questUpdate) {
            const old = this.snapshot, progress = old?.progress
            if (!old || !progress?.questsReady || v.sourceMs < old.sourceMs) break
            const change = v.questUpdate.change
            const id = change.case === 'remove' ? change.value : change.value?.questInstance
            if (id === undefined) break
            const quests = progress.quests.slice()
            const index = quests.findIndex(row => row.questInstance === id)
            const updated = new Set(this.updatedMissions)
            if (change.case === 'remove') {
              if (index >= 0) quests.splice(index, 1)
              updated.delete('quests/' + id)
            } else if (change.case === 'add' || change.case === 'update') {
              if (index >= 0) quests[index] = change.value
              else if (change.case === 'add') quests.push(change.value)
              else {
                // A missed add must not be replayed after a newer claim.
                this.snapshot = { ...old, sourceMs: v.sourceMs }
                break
              }
              updated.add('quests/' + id)
            }
            this.updatedMissions = updated
            this.snapshot = { ...old, sourceMs: v.sourceMs, progress: { ...progress, quests } }
          } else if (v.missionUpdate) {
            const old = this.snapshot, progress = old?.progress, change = v.progress
            if (!old || !progress || !change || v.sourceMs < old.sourceMs) break
            const updated = new Set(this.updatedMissions)
            for (const period of ['daily', 'weekly'] as const)
              for (const row of change[period]) updated.add(period + '/' + row.key)
            this.updatedMissions = updated
            this.snapshot = {
              ...old, sourceMs: v.sourceMs,
              progress: {
                ...progress,
                daily: mergeMissions(progress.daily, change.daily),
                weekly: mergeMissions(progress.weekly, change.weekly),
                dailyReset: change.dailyReset ?? progress.dailyReset,
                accountReset: change.accountReset ?? progress.accountReset,
              },
            }
          } else if(v.shopUpdate||v.facilityUpdate!==undefined){
            const old=this.snapshot,p=old?.progress,d=v.progress
            if(!old||!p||!d||v.sourceMs<old.sourceMs) break
            const shops=v.shopUpdate?[...d.shops,...p.shops.filter(row=>!d.shops.some(next=>next.key===row.key))]:p.shops
            const work=v.facilityUpdate!==undefined?[...d.work,...p.work.filter(row=>row.count!==v.facilityUpdate)]:p.work
            this.snapshot={...old,sourceMs:v.sourceMs,progress:{...p,shops,work}}
          } else {
            if (this.snapshot && v.sourceMs < this.snapshot.sourceMs) break
            this.snapshot = v
            this.itemUpdateMs = undefined
            this.walletUpdateMs = undefined
            this.updatedItems = new Set()
            this.updatedMissions = new Set()
            // Progress deltas advance sourceMs without refreshing the inventory.
            this.inventoryMs = v.sourceMs
          }
        }
        break
      case 'visibleTitles':
        if (body.value.instanceId === this.instanceId && accountId === this.account)
          this.titleKeys = body.value.keys
        break
      case 'mapSighting':
        this.recordPlace(body.value)
        break
      case 'zone': {
        const { zoneGeneration, zoneId } = body.value
        if (zoneGeneration === 0n) return
        this.latestZone = zoneGeneration
        this.zones.set(zoneGeneration, zoneId)
        if (this.zones.size > MAX_ZONES) {
          const oldest = this.zones.keys().next().value
          if (oldest !== undefined) {
            this.zones.delete(oldest)
            if (oldest !== this.position?.zoneGeneration) this.retirePlayers(oldest)
          }
        }
        break
      }
      case 'entity': {
        const { action, instanceId, characterId, kind, isLocal } = body.value
        if (instanceId === 0n) return
        if (action !== EntityAction.UPSERT || kind !== EntityKind.PLAYER || isLocal !== true) {
          if (instanceId === this.instanceId) this.clearPlayer()
          this.players.delete(instanceId)
          if (this.seen.delete(instanceId)) this.refreshMembers()
          if (action === EntityAction.UPSERT && kind === EntityKind.PLAYER && characterId) {
            this.players.set(instanceId, { id: characterId, generation: this.latestZone })
            if (this.players.size > MAX_PLAYERS) {
              for (const oldest of this.players.keys()) {
                if (this.seen.has(oldest)) continue
                this.players.delete(oldest)
                break
              }
            }
          }
          return
        }
        const refresh = sourceZone !== undefined && !this.account && !!accountId
        if (this.instanceId !== instanceId || this.characterId !== characterId || (!refresh && this.account !== accountId)) this.clearPlayer()
        if (this.snapshot?.characterId !== characterId) this.snapshot = undefined
        this.players.delete(instanceId)
        this.instanceId = instanceId
        this.characterId = characterId
        this.power = body.value.appearancePower
        this.account = accountId
        this.accountKnown = !!accountId
        this.guildVisit = this.accountKnown && sourceZone === this.latestZone ? sourceZone : undefined
        break
      }
      case 'characterPosition': {
        const { instanceId, x, y, zoneGeneration } = body.value
        if (!Number.isFinite(x) || !Number.isFinite(y)) return
        if (instanceId !== this.instanceId) {
          const player = this.players.get(instanceId)
          if (player && zoneGeneration && player.generation !== zoneGeneration) {
            player.generation = zoneGeneration
            if (this.seen.delete(instanceId)) this.refreshMembers()
          }
          const id = player?.id
          if (id && body.value.isTeammate && zoneGeneration && zoneGeneration === this.position?.zoneGeneration && this.roster?.has(id)) {
            this.seen.set(instanceId, { x, y, tsNs, zoneGeneration })
            this.refreshMembers()
          }
          return
        }
        if (this.position?.zoneGeneration !== zoneGeneration) {
          // Other connections may already have sent players for a later visit.
          if (this.lastLocalZone && this.lastLocalZone !== zoneGeneration) this.retirePlayers(this.lastLocalZone)
          this.lastLocalZone = zoneGeneration
          this.clearRoster()
          this.pins = []
          this.zoneId = zoneGeneration ? this.zones.get(zoneGeneration) : undefined
          const known = this.zoneId ? this.places.get(this.zoneId) : undefined
          this.sightings = known ? [...known.values()] : []
        }
        this.position = { x, y, tsNs, zoneGeneration }
        break
      }
      case 'partyRoster':
        this.applyRoster(body.value)
        break
    }
  }

  private applyRoster({ zoneGeneration, localCharacterId, change }: PartyRoster) {
    if (!localCharacterId || localCharacterId !== this.characterId ||
        !zoneGeneration || zoneGeneration !== this.position?.zoneGeneration) return
    switch (change.case) {
      case 'snapshot': {
        const ids = change.value.characterIds
        this.roster = new Set(ids)
        if (this.roster.size !== ids.length || this.roster.has('')) return this.clearRoster()
        break
      }
      case 'added':
        if (!change.value) return this.clearRoster()
        this.roster?.add(change.value)
        break
      case 'removed':
        if (change.value === localCharacterId) return this.clearRoster()
        this.roster?.delete(change.value)
        break
      default:
        return this.clearRoster()
    }
    if (this.roster?.size && !this.roster.has(localCharacterId)) return this.clearRoster()
    for (const instance of this.seen.keys()) {
      if (!this.roster?.has(this.players.get(instance)?.id ?? '')) this.seen.delete(instance)
    }
    this.refreshMembers()
    this.partySize = this.roster?.size
  }
}
