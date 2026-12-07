// Fights: the live meter, the history list and which fight is on screen.
// Meter payloads are large and replaced wholesale, so they live in shallowRefs.
import { defineStore } from 'pinia'
import { computed, ref, shallowRef } from 'vue'
import { api } from '@/lib/backend'
import { actorColors } from '@/lib/colors'
import { useReplayClock } from '@/lib/replayClock'
import { Receiver, type Tail } from '@/lib/tail'
import { theme } from '@/lib/theme'
import { usePrefsStore } from '@/stores/prefs'
import type { ActorView, FightSummary, MeterView } from '@/types'

export const useMeterStore = defineStore('meter', () => {
  const prefs = usePrefsStore()
  const live = shallowRef<MeterView | null>(null)
  const snapshot = shallowRef<MeterView | null>(null)
  /** null = follow live */
  const viewingId = ref<number | null>(null)
  const history = shallowRef<FightSummary[]>([])
  const selected = ref<number | null>(null)

  const view = computed(() => (viewingId.value === null ? live.value : snapshot.value))
  /** Actors in the ranking and chart; without pets, shares are of what is left. */
  const actors = computed(() => {
    const all = view.value?.actors ?? []
    if (prefs.showPets || !all.some((a) => a.kind === 'pet')) return all
    const kept = all.filter((a) => a.kind !== 'pet')
    const total = kept.reduce((s, a) => s + a.total, 0) || 1
    return kept.map((a) => ({ ...a, share: a.total / total }))
  })

  const selfSet = computed(() => new Set(prefs.selfNames))
  const isSelf = (a: ActorView) => a.kind === 'self' || (!!a.name && selfSet.value.has(a.name))
  /** Our own character in the view shown. */
  const me = computed(() => {
    const a = view.value?.actors ?? []
    return a.find((x) => x.kind === 'self') ?? a.find(isSelf) ?? null
  })

  const colors = computed(() => actorColors(actors.value, isSelf, theme()))
  const colorOf = (a: ActorView) => colors.value.get(a.id) ?? theme().other

  const current = computed(() => history.value.find((h) => h.current) ?? null)

  const selectedActor = computed(() => {
    // null: everyone (the detail panel shows the whole party).
    return selected.value === null ? null : actors.value.find((a) => a.id === selected.value) || null
  })

  /** A saved fight this viewer is playing again, on a clock of its own (lib/replayClock.ts). */
  const clock = useReplayClock(api.replayView, (v) => (snapshot.value = v))
  const replay = clock.replay
  let speed = 1
  function setSpeed(s: number) {
    speed = s
    clock.setSpeed(s)
  }
  function follow() {
    clock.end()
    viewingId.value = null
    snapshot.value = null
  }

  /** Show a saved fight as it ends, with the controls to play it again (from its start) in this window alone;
   * the live one is followed. The speed last picked carries over. */
  function show(id: number) {
    if (current.value?.id === id) return follow()
    if (replay.value?.id === id) return
    viewingId.value = id
    clock.open(id, speed)
  }

  // The live entry of the history list is kept current locally, at most 2×/s.
  let historyTimer = 0
  let pendingEntry: FightSummary | null = null
  function upsertCurrent(v: MeterView) {
    const top = v.actors[0]
    pendingEntry = { id: v.id, start: v.start, duration: v.duration, total: v.total, hits: v.hits, actors: v.actorCount, zone: v.zone, topActor: top?.id ?? null, topName: top?.name ?? null, player: v.actors.find((a) => a.kind === 'self')?.name ?? null, current: true, personalOnly: v.personalOnly }
    if (historyTimer) return
    historyTimer = window.setTimeout(() => {
      historyTimer = 0
      const e = pendingEntry!
      const list = history.value.slice()
      const i = list.findIndex((h) => h.id === e.id)
      if (i >= 0) list[i] = e
      else {
        for (let k = 0; k < list.length; k++) if (list[k]!.current) list[k] = { ...list[k]!, current: false }
        list.push(e)
      }
      history.value = list
    }, 500)
  }

  /** Live updates joined onto the ones before them; ahead of `live` while an update waits for the next frame. */
  const receiver = new Receiver()

  /** A live update (whole, or the end of its timelines) joined onto the ones before it; null when it
   * cannot be, and the whole fight has to be fetched. */
  const join = (t: Tail): MeterView | null => receiver.take(t)
  /** Show a live view (one `join` returned). */
  function setLive(v: MeterView) {
    live.value = v
    if (v.hits) upsertCurrent(v)
  }

  /** Fetch what is on screen again (e.g. after the chart resolution changed). */
  async function refresh() {
    if (replay.value) return clock.frame()
    const id = viewingId.value ?? live.value?.id
    if (id == null) return
    const v = await api.fight(id)
    if (!v) return
    if (viewingId.value === id) snapshot.value = v
    else if (viewingId.value === null && live.value?.id === id) {
      const j = join(v)
      if (j) setLive(j)
    }
  }

  return { live, view, actors, colorOf, me, viewingId, history, current, selected, isSelf, selectedActor, follow, show, join, setLive, refresh, replay, togglePlay: clock.togglePlay, setSpeed, seek: clock.seek }
})
