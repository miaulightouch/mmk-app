import { computed, shallowReactive, shallowRef, triggerRef } from 'vue'
import type { Fact } from '../proto/gen/mmk_pb'

export const MAX_RECENT_HITS = 4096
export const MAX_RECENT_COMBAT_EVENTS = 1024

/** Recent facts for the current source, with revisions keyed by the source's hit ID. */
export class CombatFacts {
  readonly hits = shallowReactive(new Map<bigint, Fact>())
  // Overwrite in place on the ingest path. Only order the ring when a consumer reads it.
  private readonly eventRing = shallowRef<Fact[]>([])
  private nextEvent = 0
  private readonly orderedEvents = computed(() => {
    const events = this.eventRing.value
    return events.slice(this.nextEvent).concat(events.slice(0, this.nextEvent))
  })

  get events(): Fact[] {
    return this.orderedEvents.value
  }

  processGeneration = 0n
  sourceGeneration = 0n
  private processEnded = false
  private sourceEnded = false

  resetRemote(){this.sourceGeneration=0n}
  acceptProcess(processGeneration: bigint): boolean {
    if (processGeneration <= this.processGeneration) return false
    this.processGeneration = processGeneration
    this.sourceGeneration = 0n
    this.processEnded = false
    this.clearSource()
    return true
  }

  acceptsProcess(processGeneration: bigint): boolean {
    return processGeneration === this.processGeneration && !this.processEnded
  }

  endProcess(processGeneration: bigint): boolean {
    this.acceptProcess(processGeneration)
    if (!this.acceptsProcess(processGeneration)) return false
    this.processEnded = true
    this.clearSource()
    return true
  }

  acceptSourceStarted(processGeneration: bigint, sourceGeneration: bigint): boolean {
    if (sourceGeneration === 0n) return false
    this.acceptProcess(processGeneration)
    if (!this.acceptsProcess(processGeneration) || sourceGeneration <= this.sourceGeneration) {
      return false
    }
    this.sourceGeneration = sourceGeneration
    this.clearSource()
    return true
  }

  endSource(processGeneration: bigint, sourceGeneration: bigint): boolean {
    if (!this.acceptsSource(processGeneration, sourceGeneration)) return false
    // Keep the finished source's facts available until the next source starts.
    this.sourceEnded = true
    return true
  }

  beginLegacySource() {
    this.clearSource()
    this.sourceEnded = true
  }

  applyCombatFact(processGeneration: bigint, fact: Fact): boolean {
    if (!this.acceptsSource(processGeneration, fact.sourceGeneration)) return false
    const body = fact.body
    if (body.case === 'synthetic' || body.case === undefined) return false
    if (body.case === 'visibleTitles' || body.case === 'mapSighting' || body.case === 'inventory' || body.case === 'characterPosition' || body.case === 'partyRoster') return false
    if (body.case === 'hit') {
      const { hitId, revision } = body.value
      const previous = this.hits.get(hitId)?.body
      if (previous?.case === 'hit' && previous.value.revision >= revision) return false
      this.hits.delete(hitId)
      this.hits.set(hitId, fact)
      if (this.hits.size > MAX_RECENT_HITS) {
        const oldest = this.hits.keys().next().value
        if (oldest !== undefined) this.hits.delete(oldest)
      }
    } else {
      this.eventRing.value[this.nextEvent] = fact
      this.nextEvent = (this.nextEvent + 1) % MAX_RECENT_COMBAT_EVENTS
      triggerRef(this.eventRing)
    }
    return true
  }

  get sourceActive(): boolean {
    return this.acceptsSource(this.processGeneration, this.sourceGeneration)
  }

  acceptsSource(processGeneration: bigint, sourceGeneration: bigint): boolean {
    return (
      this.acceptsProcess(processGeneration) &&
      sourceGeneration !== 0n &&
      sourceGeneration === this.sourceGeneration &&
      !this.sourceEnded
    )
  }

  private clearSource() {
    this.sourceEnded = false
    this.hits.clear()
    this.nextEvent = 0
    this.eventRing.value = []
  }
}
