import { defineStore } from 'pinia'
import { connected, remote } from '../remote'
import { computed, ref, shallowRef, watch } from 'vue'
import { combatClient, targetKey, type Entry, type Cursor, type EncounterSummary, type EncounterData, type HitDetail, type Page, type ReadTarget, type SourceSummary, type TimeRange } from '../combat/client'
import { createAliases } from '../combat/trends'
import { useSettingsStore } from './settings'
import { useCoreStore } from './core'

const pageSize = 256
const second = 1_000_000_000n

function sameRange(a: TimeRange | null, b: TimeRange | null) {
  return a?.startNs === b?.startNs && a?.endNs === b?.endNs
}

function sameSource(a: ReadTarget | undefined, b: ReadTarget | undefined) {
  return targetKey(a) === targetKey(b)
}

export const useCombatStore = defineStore('combat', () => {
  const core = useCoreStore()
  const settings = useSettingsStore()
  const locale = ref(settings.locale)
  watch(() => settings.locale, next => { locale.value = next }, { flush: 'sync' })
  const live = shallowRef<SourceSummary | null>(null)
  const saved = shallowRef<Entry | null>(null)
  const source = shallowRef<SourceSummary | null>(null)
  const page = shallowRef<Page | null>(null)
  const selection = shallowRef<TimeRange | null>(null)
  const recent = ref(false)
  const position = ref<bigint | null>(null)
  const first = computed(() => BigInt(saved.value?.firstNs ?? page.value?.firstTsNs ?? 0))
  const last = computed(() => {
    if (saved.value) return BigInt(saved.value.throughNs)
    const fact = BigInt(page.value?.lastTsNs ?? 0)
    const progress = page.value?.hasEncounters && page.value.observedThroughNs
    return progress && BigInt(progress) > fact ? BigInt(progress) : fact
  })
  const head = computed(() => position.value ?? last.value)
  const playing = ref(false)
  const failed = ref(false)
  const reviewError = ref<'recordChanged' | 'queryFailed' | null>(null)
  const loading = ref(false)
  const personal = ref(false)
  const encounter = shallowRef<EncounterData | null>(null)
  // A seek temporarily unmounts the skill table while loading a new slice.
  const expandedSkill = ref<string | null>(null)
  const rawDetail = shallowRef<HitDetail | null>(null)
  const detail = computed(() => {
    const value = rawDetail.value
    if (!value || position.value === null) return value
    return { ...value, revisions: value.revisions.filter(row => BigInt(row.tsNs) <= head.value) }
  })
  const detailFailed = ref(false)
  const aliases = shallowRef(createAliases())
  const sessionKey = computed(() => targetKey(source.value?.target))
  watch(sessionKey, () => { aliases.value = createAliases() }, { flush: 'sync' })
  let pinned: EncounterSummary | undefined
  let cached: EncounterData | null = null
  let inspection = 0
  let inspecting: string | null = null

  function clearDetail() {
    inspection++
    rawDetail.value = null
    inspecting = null
    detailFailed.value = false
  }

  async function inspectHit(hitId: string) {
    clearDetail()
    const ticket = inspection
    const snapshot = encounter.value
    if (!snapshot?.points.some(p => p.kind === 'hit' && p.hitId === hitId)) return
    inspecting = hitId
    const { target, version } = snapshot
    try {
      const response = snapshot.playheadNs
        ? await combatClient.hit(target, hitId, version, snapshot.playheadNs)
        : await combatClient.hit(target, hitId, version)
      if (ticket !== inspection || source.value?.version !== version ||
        snapshot.playheadNs !== encounter.value?.playheadNs) return
      rawDetail.value = response
    } catch (error) {
      if (ticket !== inspection) return
      if (saved.value && (error === 'stale' || error === 'notFound')) {
        invalidateReview(error)
        return
      }
      detailFailed.value = true
      if (error === 'stale') await read()
    }
  }

  // Keep the full set of points private. Replaying or selecting a range
  // needs only the first page of its aggregates, even in a long encounter.
  async function loadEncounter(result: Page, ticket: number, playheadNs?: string) {
    const battle = pinned && !saved.value && result.battles?.find(b =>
      b.firstTsNs === pinned?.firstTsNs && b.firstIngestOrder === pinned.firstIngestOrder)
    const key = battle ? {
      target: result.target, version: result.version,
      firstTsNs: battle.firstTsNs, firstIngestOrder: battle.firstIngestOrder,
    } : result.latestEncounter
    if (!key) return null
    const { target, version } = key
    if (!sameSource(target, result.target) || version !== result.version) throw 'stale'
    const prior = cached
    const match = prior && !saved.value && sameSource(target, prior.target) && version === prior.version &&
      key.firstTsNs === prior.encounter.firstTsNs && key.firstIngestOrder === prior.encounter.firstIngestOrder
    let full = match ? prior : playheadNs
      ? await combatClient.encounter(key, null, playheadNs)
      : await combatClient.encounter(key)
    if (ticket !== epoch) return null
    const summary = async (range: TimeRange | null, throughPlayhead = false) => {
      const page = await combatClient.query({ target, version, encounter: key, range, throughPlayhead, limit: 1, ...(playheadNs && { playheadNs }) })
      if (!sameSource(target, page.target) || page.version !== version ||
        page.encounter?.firstTsNs !== key.firstTsNs || page.encounter.firstIngestOrder !== key.firstIngestOrder ||
        !sameRange(page.range, range) || !page.stats || !page.analysis) throw 'stale'
      return { ...full, ...page.analysis, range, stats: page.stats, observedThroughNs: page.observedThroughNs }
    }
    if (match && result.observedThroughNs !== full.observedThroughNs && !full.end) {
      full = { ...await summary(null), points: full.points }
    }
    if (ticket !== epoch) return null
    cached = full
    const start = BigInt(full.startNs)
    const stop = BigInt(full.endNs ?? full.points.at(-1)?.tsNs ?? full.startNs)
    const latestFact = BigInt(result.lastTsNs ?? stop)
    const progress = BigInt(result.observedThroughNs ?? latestFact)
    const through = playheadNs ? BigInt(playheadNs) : position.value ?? (progress > latestFact ? progress : latestFact)
    const visibleEnd = through < stop ? through : stop
    const axisEndNs = String(visibleEnd)
    if (!selection.value && !recent.value && through >= stop) return full

    // Anchor the rolling window to the source, then intersect the encounter.
    // Only a cursor includes ties. An explicit selection remains half-open.
    const from = recent.value ? through - 30n * second : BigInt(selection.value?.startNs ?? start)
    const left = from > start ? from : start
    const requestedEnd = selection.value ? BigInt(selection.value.endNs) : null
    const throughPlayhead = requestedEnd === null || requestedEnd > visibleEnd
    const right = throughPlayhead ? visibleEnd + 1n : requestedEnd
    if (left >= right || full.completeness === 'incomplete') return null
    const slice = await summary({ startNs: String(left), endNs: String(right) }, throughPlayhead)
    const visible = (p: { tsNs: string }) => {
      const time = BigInt(p.tsNs)
      return time >= left && time < right
    }
    return { ...slice, axisEndNs, end: null, points: full.points.filter(visible), effects: full.effects.filter(visible) }
  }

  // Source timestamps stay as integers throughout. The playhead itself is
  // inclusive. A null range includes even the maximum signed timestamp.
  const range = computed<TimeRange | null>(() => {
    if (saved.value || !page.value?.firstTsNs) return null
    if (!recent.value && !selection.value && position.value === null) return null
    const start = selection.value ? BigInt(selection.value.startNs) :
      recent.value ? head.value - 30n * second : first.value
    const end = selection.value ? BigInt(selection.value.endNs) : head.value + 1n
    return {
      startNs: String(start < first.value ? first.value : start),
      endNs: String(end > head.value ? head.value + 1n : end),
    }
  })

  let epoch = 0
  let probe = 0
  let pending: 'first' | Cursor | null = null
  let reading: Promise<void> | null = null

  function reset(keepSession = false) {
    pinned = undefined
    epoch++
    // Replay errors and selections must not discard an in-flight authorization check.
    if (!keepSession) probe++
    pending = null
    cached = null
    expandedSkill.value = null
    encounter.value = null
    clearDetail()
    if (!keepSession) live.value = null
    saved.value = null
    source.value = null
    page.value = null
    selection.value = null
    recent.value = false
    position.value = null
    playing.value = false
    failed.value = false
    reviewError.value = null
  }

  function invalidateReview(error: unknown) {
    reset(true)
    reviewError.value = error === 'stale' || error === 'notFound' ? 'recordChanged' : 'queryFailed'
  }

  async function drain() {
    loading.value = true
    let stale = false
    try {
      while (pending && source.value) {
        const ticket = epoch
        const { target } = source.value
        const cursor: Cursor | null = pending === 'first' ? null : pending
        pending = null
        try {
          const requested = range.value
          // Freeze one receipt prefix across every page and the hit inspector.
          const playheadNs = saved.value && position.value !== null ? String(position.value) : undefined
          const result = await combatClient.query({
            target, range: requested, newestFirst: true, limit: pageSize,
            ...(saved.value && { version: saved.value.version }),
            ...(playheadNs && { playheadNs }),
            ...(cursor && { cursor, version: cursor.version }),
          })
          if (ticket !== epoch) continue
          if (!sameSource(target, result.target) || ('shared' in target && target.shared.region !== result.region)) throw 'stale'
          if (cursor && result.version !== cursor.version) {
            pending = 'first'
            continue
          }
          if (cursor && page.value?.version === result.version && sameSource(page.value.target, result.target)) {
            result.battles = page.value.battles
          }
          const boundsChanged = page.value?.firstTsNs !== result.firstTsNs ||
            page.value?.lastTsNs !== result.lastTsNs || page.value?.observedThroughNs !== result.observedThroughNs
          if (saved.value && (result.version !== saved.value.version ||
              (playheadNs && result.observedThroughNs !== playheadNs))) throw 'stale'
          const next = await loadEncounter(result, ticket, playheadNs)
          if (ticket !== epoch) continue
          if (source.value && BigInt(source.value.version) > BigInt(result.version)) {
            if (stale) throw 'stale'
            stale = true
            pending = 'first'
            continue
          }
          // A moving playhead can change aggregates many times within
          // one immutable evidence version. Keep that inspection in flight.
          const prior = encounter.value
          if (inspecting && (!next || !prior || next.version !== prior.version ||
            !sameSource(next.target, prior.target) ||
            next.encounter.firstTsNs !== prior.encounter.firstTsNs ||
            next.encounter.firstIngestOrder !== prior.encounter.firstIngestOrder ||
            !next.points.some(p => p.kind === 'hit' && p.hitId === inspecting))) clearDetail()
          if (!next) expandedSkill.value = null
          encounter.value = next
          page.value = result
          if (boundsChanged && !saved.value) {
            // Retention may advance the first timestamp past a paused
            // position. Keep the pause and discard an evicted selection.
            if (position.value !== null) {
              position.value = clamp(position.value)
            }
            if (selection.value) {
              const { startNs, endNs } = selection.value
              if (BigInt(endNs) <= first.value || BigInt(startNs) > head.value) {
                selection.value = null
              } else if (BigInt(startNs) < first.value) {
                selection.value = { startNs: String(first.value), endNs }
              }
            }
            if (!sameRange(requested, range.value)) pending = 'first'
          }
          if (BigInt(result.version) >= BigInt(source.value.version)) {
            const { version, region, ended, completeness, observedThroughNs } = result
            source.value = { target, version, region, ended, completeness, observedThroughNs }
          }
          failed.value = false
        } catch (error) {
          if (ticket !== epoch) continue
          if (saved.value) {
            invalidateReview(error)
          } else if (error === 'stale' && !stale) {
            stale = true
            pending = 'first'
          } else {
            clearDetail()
            encounter.value = null
            expandedSkill.value = null
            failed.value = true
          }
        }
      }
    } finally {
      loading.value = false
      reading = null
    }
  }

  // Only one potentially expensive snapshot query at a time. Multiple
  // updates during a read consume one more query at the newest position.
  function read(kind: 'first' | Cursor = 'first'): Promise<void> {
    if (!source.value) return Promise.resolve()
    pending = kind
    reading ??= Promise.resolve().then(drain)
    return reading
  }

  async function probeCurrent() {
    if (remote && !connected.value) return
    const ticket = ++probe
    let summary
    try {
      summary = await combatClient.current()
    } catch {
      if (ticket === probe) {
        // A temporary live-source failure does not revoke the share.
        if (remote && connected.value && (saved.value || reviewError.value)) {
          live.value = null
          return
        }
        if (saved.value || live.value?.accountConfirmed) reset()
        failed.value = true
      }
      return
    }
    if (ticket !== probe) return
    if (summary && 'session' in summary.target &&
      BigInt(summary.target.session.process) < core.combatFacts.processGeneration) return
    // A shared archive is independent of the desktop's current visit.
    if (remote && (saved.value || reviewError.value)) {
      live.value = summary
      return
    }
    if (!sameSource(live.value?.target, summary?.target) ||
        live.value?.historyVisit !== summary?.historyVisit ||
        (live.value?.accountConfirmed && !summary?.accountConfirmed)) reset()
    live.value = summary
    // Refresh authorization, but wait for an explicit selection after a failed replay.
    if (saved.value || reviewError.value) return
    if (!summary) return
    source.value = summary
    if (!failed.value && page.value?.version === summary.version &&
        (!page.value.hasEncounters || page.value.observedThroughNs === summary.observedThroughNs)) return
    void read()
  }

  async function refresh() {
    await probeCurrent()
    await reading
  }

  function review(entry?: Entry) {
    const session = live.value
    if (remote && entry) {
      const { region, alias, id: savedId, version } = entry
      if (!connected.value || !region || !alias) return Promise.resolve()
      reset(true)
      saved.value = entry
      source.value = { target: { shared: { saved: savedId, region, alias } }, region,
        ended: true, version, completeness: entry.complete ? 'complete' : 'unknown' }
      return read()
    }
    if (!session || (entry && !session.accountConfirmed)) return Promise.resolve()
    reset(true)
    saved.value = entry ?? null
    source.value = entry
      ? { ...session, target: { saved: entry.id }, ended: true, version: entry.version }
      : session
    return read()
  }

  let checking = false
  let changed = false
  async function scheduleRefresh() {
    changed = true
    if (checking) return
    checking = true
    try {
      while (changed) {
        changed = false
        await probeCurrent()
      }
    } finally {
      checking = false
    }
  }

  const pageOffset = computed(() => {
    const snapshot = page.value
    if (!snapshot) return 0
    return (snapshot.nextCursor?.offset ?? snapshot.total) - snapshot.rows.length
  })

  function previousPage() {
    const snapshot = page.value
    if (reading || !snapshot || pageOffset.value <= 0) return Promise.resolve()
    if (pageOffset.value <= pageSize) return read()
    const { target, version, range } = snapshot
    const playheadNs = saved.value && position.value !== null ? String(position.value) : undefined
    return read({ target, version, range, ...(playheadNs && { playheadNs }), newestFirst: true, offset: pageOffset.value - pageSize })
  }

  function nextPage() {
    if (reading || !page.value?.nextCursor) return Promise.resolve()
    return read(page.value.nextCursor)
  }

  function select(value: TimeRange | null) {
    selection.value = value
    recent.value = false
    epoch++
    return read()
  }

  function lastThirty() {
    selection.value = null
    recent.value = true
    epoch++
    return read()
  }

  function latest() {
    pinned = undefined
    epoch++
    position.value = null
    playing.value = false
    return read()
  }

  function clamp(time: bigint) {
    return time < first.value ? first.value : time > last.value ? last.value : time
  }

  function pause() {
    epoch++
    position.value = head.value
    playing.value = false
    return read()
  }

  function jumpBattle(battle: EncounterSummary) {
    selection.value = null
    recent.value = false
    if (!battle.end && page.value?.battles?.at(-1)?.firstIngestOrder === battle.firstIngestOrder) return latest()
    return seek(BigInt(battle.end?.tsNs ?? battle.lastTsNs), false, battle)
  }

  function seek(time: bigint, play = false, battle?: EncounterSummary) {
    pinned = battle
    if (!battle && time >= last.value) return latest()
    epoch++
    encounter.value = null
    clearDetail()
    if (saved.value) page.value = null
    position.value = clamp(time)
    playing.value = play
    if (selection.value && BigInt(selection.value.startNs) > head.value) {
      selection.value = null
    }
    return read()
  }

  // Animation moves the playhead every frame. Refreshing summaries is
  // independent and unnecessary while the selection remains fixed.
  function advance(delta: bigint, sample: boolean) {
    if (!playing.value) return
    pinned = undefined
    const time = head.value + delta
    if (time >= last.value) return latest()
    position.value = time
    if (sample && (saved.value || !sameRange(range.value, page.value?.range ?? null))) return read()
  }

  if (remote) watch(connected, online => { if (!online) reset() }, { flush: 'sync' })

  // The process changes before its first SourceStarted. Invalidate the old
  // account synchronously, including reads that were already in flight.
  watch(() => core.combatFacts.processGeneration, generation => {
    if (remote && (saved.value || reviewError.value)) { live.value = null; return }
    const target = live.value?.target
    if (target && 'session' in target && BigInt(target.session.process) < generation) reset()
  }, { flush: 'sync' })
  watch(() => core.combatFacts.sourceGeneration, generation => {
    if (!generation) return
    if (remote && (saved.value || reviewError.value)) { live.value = null; return }
    const target = live.value?.target
    const session = target && 'session' in target ? target.session : undefined
    if (session?.process !== String(core.combatFacts.processGeneration) ||
      session.source !== String(generation)) reset()
    void refresh()
  }, { flush: 'sync' })
  // The state updates include Pongs, so a dropped frontend batch or final
  // completeness update can still be detected without polling on a timer.
  watch(() => [core.state, core.captureEnded, core.sourceCommands, core.factsReceived],
    () => void scheduleRefresh())

  return {
    live, saved, review, reviewError, invalidateReview, source, page, selection, locale, personal, recent, position, first, last, head, playing, failed, loading,
    encounter, expandedSkill, detail, detailFailed, inspectHit, clearDetail, aliases, sessionKey,
    refresh, pageOffset, nextPage, previousPage, select, lastThirty, latest, seek, jumpBattle, pause, advance,
  }
})
