import { EntityAction, EntityKind, type Fact, type PartyRoster, Region } from '../proto/gen/mmk_pb'

interface Observation {
  x: number
  y: number
  tsNs: bigint
  zoneGeneration?: bigint
}

// A zone may belong to another connection. Keep recent entries by generation
// until the local position tells us which one to use.
const MAX_ZONES = 128

/** Consumes facts in arrival order after process and source filtering. */
export class CharacterOverview {
  region?: Region
  ended = false
  private account?: string
  guildLines: {ms:bigint,text:string}[]=[]
  sourceMs=0n
  inventoryMs?: bigint
  private snapshot?: import("../proto/gen/mmk_pb").InventorySnapshot
  get inventory() {
    return this.characterId && this.snapshot?.characterId === this.characterId ? this.snapshot : undefined
  }
  power?: import("../proto/gen/mmk_pb").AppearancePower
  accountKnown = false
  position?: Observation
  zoneId?: bigint
  partySize?: number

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
    this.zones.clear()
    this.clearPlayer()
  }

  private clearPlayer() {
    this.inventoryMs = undefined
    this.guildLines=[]
    this.account = undefined
    this.snapshot = undefined
    this.instanceId = undefined
    this.characterId = undefined
    this.power = undefined
    this.accountKnown = false
    this.position = undefined
    this.zoneId = undefined
    this.clearRoster()
  }

  private clearRoster() {
    this.roster = undefined
    this.partySize = undefined
  }

  apply({ body, region, tsNs, accountId }: Fact) {
    if (this.ended || (region !== Region.TW && region !== Region.JP)) return
    if (this.region !== undefined && region !== this.region) return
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
          if(v.shopUpdate||v.facilityUpdate!==undefined){
            const old=this.snapshot,p=old?.progress,d=v.progress
            if(!old||!p||!d||v.sourceMs<old.sourceMs) break
            const shops=v.shopUpdate?[...d.shops,...p.shops.filter(row=>!d.shops.some(next=>next.key===row.key))]:p.shops
            const work=v.facilityUpdate!==undefined?[...d.work,...p.work.filter(row=>row.count!==v.facilityUpdate)]:p.work
            this.snapshot={...old,sourceMs:v.sourceMs,progress:{...p,shops,work}}
          } else {
            this.snapshot = v
            // Progress deltas advance sourceMs without refreshing the inventory.
            this.inventoryMs = v.sourceMs
          }
        }
        break
      case 'zone': {
        const { zoneGeneration, zoneId } = body.value
        if (zoneGeneration === 0n) return
        this.zones.set(zoneGeneration, zoneId)
        if (this.zones.size > MAX_ZONES) {
          const oldest = this.zones.keys().next().value
          if (oldest !== undefined) this.zones.delete(oldest)
        }
        break
      }
      case 'entity': {
        const { action, instanceId, characterId, kind, isLocal } = body.value
        if (instanceId === 0n) return
        if (action !== EntityAction.UPSERT || kind !== EntityKind.PLAYER || isLocal !== true) {
          if (instanceId === this.instanceId) this.clearPlayer()
          return
        }
        if (this.instanceId !== instanceId || this.characterId !== characterId || this.account !== accountId) this.clearPlayer()
        if (this.snapshot?.characterId !== characterId) this.snapshot = undefined
        this.instanceId = instanceId
        this.characterId = characterId
        this.power = body.value.appearancePower
        this.account = accountId
        this.accountKnown = !!accountId
        break
      }
      case 'characterPosition': {
        const { instanceId, x, y, zoneGeneration } = body.value
        if (instanceId !== this.instanceId || !Number.isFinite(x) || !Number.isFinite(y)) return
        if (this.position?.zoneGeneration !== zoneGeneration) {
          this.clearRoster()
          this.zoneId = zoneGeneration ? this.zones.get(zoneGeneration) : undefined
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
    this.partySize = this.roster?.size
  }
}
