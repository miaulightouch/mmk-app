import { InventoryDetails_Location as Location, NameKind, type InventorySnapshot, type Wallet, MapSighting_Kind, type MapSighting, EntityAction, EntityKind, type Entity, type Fact, type PartyRoster, Region } from '../proto/gen/mmk_pb'

import { replaceShop, validClock, verifyShop, withShop } from './shop'
import { missionSnapshot, updateMissions, type MissionCycles } from './missionCycles'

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

const week = 604800000n
function jobDeadline(source: bigint, at?: bigint, previous?: bigint) {
  if (at === undefined || at < 946684800000n || at >= 4102444800000n ||
      source < 946684800000n || source >= 4102444800000n || at < source - week) return
  // Beyond the normal window, accept only a confirmed one-week transition
  // within one display minute of the boundary. This is not a clock correction.
  if (at === previous || at <= source + week ||
      (previous !== undefined && previous - source < 60000n && at === previous + week)) return at
}

function pairedCharacter(id?: string) {
  return !!id && /^[1-9][0-9]{0,18}$/.test(id) && BigInt(id) <= 9223372036854775807n
}

function fullInventory(row: InventorySnapshot) {
  return row.guildLine === undefined && !row.jobResetUpdate && !row.shopUpdate &&
    !row.itemUpdate && !row.questUpdate && !row.missionUpdate && row.facilityUpdate === undefined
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
  // Source-wide, independent of player changes and snapshot loss.
  sourceLive?: boolean
  private account?: string
  guildSession = 0
  guildVisit?: bigint
  guildLines: { ms: bigint, text: string }[] = []
  sourceMs=0n
  private lastFactMs = 0n
  // Scoped to the current player. Keep a valid observation even if a
  // later fact or EOF has a clock outside the displayable range.
  workSourceMs = 0n
  private workUpdateMs?: bigint
  private workFullNs?: bigint

  private observeWorkTime(ms: bigint) {
    if (ms > this.workSourceMs && validClock(ms)) this.workSourceMs = ms
  }

  endSource(recordingEofNs?: bigint) {
    if (recordingEofNs !== undefined) {
      this.sourceMs = recordingEofNs / 1_000_000n
      this.observeWorkTime(this.sourceMs)
    }
    this.ended = true
  }

  get missionSourceMs() {
    // A recording's EOF may predate a fact already seen on this source.
    const source = this.lastFactMs > this.sourceMs ? this.lastFactMs : this.sourceMs
    const snapshot = this.snapshot?.sourceMs ?? 0n
    return snapshot > source ? snapshot : source
  }
  inventoryMs?: bigint
  itemUpdateMs?: bigint
  walletUpdateMs?: bigint
  updatedItems = new Set<bigint>()
  missionCycles?: MissionCycles
  updatedMissions = new Set<string>()
  private inventoryNs?: bigint
  private jobResetNs?: bigint
  private shopNs?: bigint
  private shopBeforeZoneNs?: bigint
  // The visible player can outlive the latest entry on another connection.
  private ownerVisit?: bigint
  private shopScopeRequired = false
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
  // Source-local lower bound only. Maps, guild history and estimates still
  // require a real Zone. Losing facts cannot rewind a known visit.
  personalVisit?: bigint
  private inferredVisit = false
  private stampedPlayer = false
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
    this.personalVisit = undefined
    this.inferredVisit = false
    this.stampedPlayer = false
    this.sourceLive = undefined
    this.ended = false
    this.invalidate()
  }

  // A reset or loss can retire observations without reopening an ended source.
  invalidate() {
    this.sourceMs=0n
    this.lastFactMs = 0n
    if (!this.personalVisit) this.region = undefined
    this.snapshot = undefined
    this.players.clear()
    this.latestZone = undefined
    this.shopScopeRequired = !!this.personalVisit
    this.lastLocalZone = undefined
    this.places.clear()
    this.zones.clear()
    this.clearPlayer()
  }

  private clearPlayer() {
    this.workSourceMs = 0n
    this.workUpdateMs = undefined
    this.workFullNs = undefined
    this.sightings = []
    this.pins = []
    this.inventoryNs = undefined
    this.jobResetNs = undefined
    this.shopNs = undefined
    this.ownerVisit = undefined
    this.shopBeforeZoneNs = undefined
    this.inventoryMs = undefined
    this.itemUpdateMs = undefined
    this.walletUpdateMs = undefined
    this.updatedItems = new Set()
    this.missionCycles = undefined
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

  private enterVisit(visit: bigint, inferred: boolean) {
    if (visit === this.personalVisit) {
      // A late marker cannot grant estimates to the same earlier shop
      // evidence. History and reminder baselines keep their normal ordering.
      if (this.inferredVisit && !inferred) this.shopBeforeZoneNs = this.shopNs
      this.inferredVisit = inferred
      return
    }
    this.inferredVisit = inferred
    this.shopBeforeZoneNs = undefined
    this.guildVisit = undefined
    if (this.personalVisit || this.confirmed || inferred) {
      // Keep ordinary inventory for the same player, but never carry
      // purchase estimates or snapshot order across separate visits.
      this.shopScopeRequired = true
      this.shopNs = undefined
      this.jobResetNs = undefined
      this.inventoryNs = undefined
      const old = this.snapshot
      if (old?.progress) this.snapshot = { ...old, progress: {
        ...old.progress, purchasesComplete: false, manualTabsComplete: false,
      } }
    }
    this.personalVisit = visit
  }

  private acceptEntity(e: Entity, visit: bigint | undefined, personal: boolean, source: bigint) {
    if (e.instanceId <= 0n) return false
    if (!e.isLocal || e.kind !== EntityKind.PLAYER || e.action !== EntityAction.UPSERT) {
      // Keep indexing both connections while the earlier party is visible.
      // A tagged retirement of the local instance must match its owner.
      if (!visit || !this.personalVisit) return true
      const visible = this.ownerVisit ?? this.position?.zoneGeneration
      if (e.instanceId === this.instanceId) return visit === (visible ?? this.personalVisit)
      return visit === visible || visit === this.personalVisit
    }
    if (!visit) return !this.stampedPlayer
    if (this.personalVisit && visit < this.personalVisit) return false
    // A source-only legacy confirmation without a Zone can enrich an
    // anonymous player but does not prove a visit boundary on its own.
    if (!this.personalVisit && !personal) return true
    if (this.inferredVisit || visit !== this.personalVisit) {
      const id = e.characterId
      if (source <= 0n || !pairedCharacter(id)) {
        // Preserve opaque synthetic IDs only as untrusted ordinary input.
        return !this.personalVisit && !!id?.trim() && !/^[+-]?\d+$/.test(id.trim())
      }
      this.enterVisit(visit, true)
    }
    this.stampedPlayer = true
    return true
  }

  /** Returns a full inventory only when it replaced the visible baseline. */
  apply(fact: Fact) {
    const baseline = this.applyFact(fact)
    // Only the accepted snapshot can advance processing time. It may
    // carry a later observation than the enclosing event.
    if (fact.body.case === 'inventory' && this.snapshot) {
      const ms = this.snapshot.sourceMs
      this.observeWorkTime(ms)
      if (validClock(ms) && (this.workUpdateMs === undefined || ms > this.workUpdateMs)) this.workUpdateMs = ms
      if (baseline && validClock(ms) && validClock(fact.tsNs / 1_000_000n)) this.workFullNs = fact.tsNs
    }
    return baseline
  }

  // A broken shared inventory clock must not block a later queue replacement.
  // Only the work rows may recover. Never lower the cursor for other fields.
  private replaceWork(v: InventorySnapshot, fullNs?: bigint) {
    const old = this.snapshot, progress = old?.progress, change = v.progress
    if (!old || !progress || !change || v.liveCapture !== old.liveCapture) return
    const trusted = validClock(v.sourceMs)
    if (this.workUpdateMs !== undefined && (!trusted || v.sourceMs < this.workUpdateMs)) return
    if (!trusted && v.sourceMs < old.sourceMs) return
    if (fullNs !== undefined) {
      if (!trusted || !validClock(fullNs / 1_000_000n) ||
          (this.workFullNs !== undefined && fullNs < this.workFullNs)) return
      this.workFullNs = fullNs
    }
    if (trusted) {
      this.workUpdateMs = v.sourceMs
      this.observeWorkTime(v.sourceMs)
    }
    const work = fullNs !== undefined ? change.work
      : [...change.work, ...progress.work.filter(row => row.count !== v.facilityUpdate)]
    const sourceMs = fullNs === undefined && v.sourceMs > old.sourceMs ? v.sourceMs : old.sourceMs
    this.snapshot = { ...old, sourceMs, progress: { ...progress, work } }
  }

  private applyFact({ body, region, tsNs, accountId, sourceZone, personalZone, sourceGeneration }: Fact) {
    if (this.ended || (region !== Region.TW && region !== Region.JP)) return
    if (this.region !== undefined && region !== this.region) {
      this.guildVisit = undefined
      return
    }
    const visit = personalZone ?? sourceZone
    if (body.case === 'zone') {
      const zone = body.value.zoneGeneration
      if (zone <= 0n || zone < (this.personalVisit ?? 0n) || zone === this.latestZone) return
      this.enterVisit(zone, false)
    }
    if (body.case === 'entity' || body.case === 'inventory') {
      if (visit !== undefined && visit <= 0n) return
      if (personalZone !== undefined && sourceZone !== undefined && personalZone !== sourceZone) return
      if (body.case === 'entity') {
        if (!this.acceptEntity(body.value, visit, personalZone !== undefined, sourceGeneration)) return
      } else {
        // Reject foreign shop observations before they advance any clock.
        const row = body.value
        // A legacy owner may still be visible when the first Zone arrives.
        // Its earlier stamp cannot pair inventory until the player is confirmed again.
        if (visit && this.personalVisit && (!this.stampedPlayer || visit !== this.personalVisit)) return
        if (visit && (visit !== this.ownerVisit || this.instanceId !== row.instanceId ||
          this.characterId !== row.characterId || this.account !== accountId)) return
        if (!visit && this.stampedPlayer && fullInventory(row)) return
      }
    }
    if (this.guildVisit !== undefined && this.guildVisit === sourceZone &&
        body.case !== 'inventory' && accountId !== this.account) this.guildVisit = undefined
    this.region ??= region
    if(tsNs/1000000n>this.sourceMs)this.sourceMs=tsNs/1000000n
    this.lastFactMs = this.sourceMs
    this.observeWorkTime(tsNs / 1_000_000n)
    switch (body.case) {
      case 'inventory':
        if (this.confirmed && this.instanceId === body.value.instanceId && accountId === this.account && this.characterId === body.value.characterId) {
          const v=body.value
          const scoped = visit === undefined
            ? !this.shopScopeRequired
            : visit === this.latestZone && visit === this.ownerVisit
          const timed = scoped && v.sourceMs === tsNs / 1000000n && validClock(v.sourceMs) &&
            (this.sourceLive === undefined || v.liveCapture === this.sourceLive)
          // Legacy history may only supply a millisecond timestamp.
          const shopTime = tsNs < 1000000n && v.progress?.purchasesComplete === undefined &&
            v.progress?.manualTabsComplete === undefined ? v.sourceMs * 1000000n : tsNs
          if (v.shopUpdate) {
            const old = this.snapshot, p = old?.progress
            if (!old || !p || v.liveCapture !== old.liveCapture) break
            const stale = this.shopNs !== undefined && shopTime < this.shopNs
            if (stale && !p.purchasesComplete && !p.manualTabsComplete) break
            const progress = replaceShop(p, v.progress, timed, stale)
            if (!stale) this.shopNs = shopTime
            this.snapshot = { ...old, progress }
            break
          }
          if (v.jobResetUpdate) {
            const old = this.snapshot, progress = old?.progress
            if (!old || !progress || v.liveCapture !== old.liveCapture ||
                this.inventoryMs === undefined || v.sourceMs < this.inventoryMs ||
                (sourceZone !== undefined && sourceZone !== this.personalVisit) ||
                (this.jobResetNs !== undefined && tsNs < this.jobResetNs)) break
            const at = jobDeadline(v.sourceMs, v.progress?.jobReset, progress.jobReset)
            if (at === undefined || (progress.jobReset !== undefined && at < progress.jobReset)) break
            this.jobResetNs = tsNs
            if (at !== progress.jobReset) this.snapshot = { ...old, progress: { ...progress, jobReset: at } }
            break
          }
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
            if (!old || !progress || !this.missionCycles || !change || v.sourceMs < old.sourceMs) break
            const updated = new Set(this.updatedMissions)
            const next = updateMissions(progress, this.missionCycles, v.sourceMs, change, updated)
            this.missionCycles = next.cycles
            this.updatedMissions = updated
            this.snapshot = { ...old, sourceMs: v.sourceMs, progress: next.progress }
          } else if (v.facilityUpdate !== undefined) {
            this.replaceWork(v)
          } else {
            // Only full snapshots advance this cursor. A later job announcement
            // cannot disqualify an otherwise fresh inventory snapshot.
            if (this.inventoryNs !== undefined && tsNs < this.inventoryNs) {
              if (!validClock(this.inventoryNs / 1_000_000n)) this.replaceWork(v, tsNs)
              break
            }
            // A full snapshot can be newer for one domain and older for the
            // other. Only compare the schedule against its own observations.
            const old = this.snapshot
            const currentJob = this.jobResetNs === undefined || tsNs >= this.jobResetNs
            const jobReset = currentJob
              ? jobDeadline(v.sourceMs, v.progress?.jobReset) : old?.progress?.jobReset
            const currentShop = this.shopNs === undefined || shopTime >= this.shopNs
            const fresh = this.shopBeforeZoneNs === undefined || shopTime > this.shopBeforeZoneNs
            let progress = v.progress && verifyShop(v.progress, currentShop && fresh && timed && !!v.details)
            if (old && this.inventoryNs !== undefined && v.sourceMs < old.sourceMs) {
              if (!old.progress || !progress || old.liveCapture !== v.liveCapture) break
              if (currentJob) this.jobResetNs = tsNs
              if (currentShop) this.shopNs = shopTime
              const merged = currentShop ? withShop(old.progress, progress) : old.progress
              this.snapshot = { ...old, progress: { ...merged, jobReset } }
              if (!validClock(old.sourceMs)) this.replaceWork(v, tsNs)
              break
            }
            if (currentJob) this.jobResetNs = tsNs
            if (currentShop) this.shopNs = shopTime
            else if (old?.progress && progress) progress = withShop(progress, old.progress)
            this.snapshot = progress && jobReset !== progress.jobReset
              ? { ...v, progress: { ...progress, jobReset } } : { ...v, progress }
            this.missionCycles = v.progress && missionSnapshot(v.sourceMs, v.progress)
            this.itemUpdateMs = undefined
            this.walletUpdateMs = undefined
            this.updatedItems = new Set()
            this.updatedMissions = new Set()
            // A Zone can come from another connection. Keep protecting the
            // visible work until a full snapshot actually starts a new visit.
            if (this.inventoryNs === undefined) {
              this.workUpdateMs = undefined
              this.workFullNs = undefined
            }
            // Progress deltas advance sourceMs without refreshing the inventory.
            this.inventoryMs = v.sourceMs
            this.inventoryNs = tsNs
            return v
          }
        }
        break
      case 'visibleTitles':
        if (body.value.instanceId === this.instanceId && accountId === this.account &&
          (visit === undefined || visit === this.ownerVisit))
          this.titleKeys = body.value.keys
        break
      case 'mapSighting':
        this.recordPlace(body.value)
        break
      case 'zone': {
        const { zoneGeneration, zoneId } = body.value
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
        if (action !== EntityAction.UPSERT || kind !== EntityKind.PLAYER || isLocal !== true) {
          if (instanceId === this.instanceId) this.clearPlayer()
          this.players.delete(instanceId)
          if (this.seen.delete(instanceId)) this.refreshMembers()
          if (action === EntityAction.UPSERT && kind === EntityKind.PLAYER && characterId) {
            this.players.set(instanceId, { id: characterId, generation: visit ?? this.latestZone })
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
        const refresh = sourceZone !== undefined && !this.account && !!accountId &&
          (!this.personalVisit || this.ownerVisit === visit)
        if (this.instanceId !== instanceId || this.characterId !== characterId || (!refresh && this.account !== accountId)) {
          const at = this.instanceId === undefined ? this.workSourceMs : tsNs / 1_000_000n
          this.clearPlayer()
          this.observeWorkTime(at)
        }
        if (this.snapshot?.characterId !== characterId) this.snapshot = undefined
        this.players.delete(instanceId)
        this.ownerVisit = visit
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
