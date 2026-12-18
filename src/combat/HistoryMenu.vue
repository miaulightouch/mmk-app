<script setup lang="ts">
import {remote} from '../remote'
import { computed, inject, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { routerKey } from 'vue-router'
import { Region } from '../proto/gen/mmk_pb'
import { useCombatStore } from '../stores/combat'
import { combatClient, targetKey, type Entry } from './client'
import { clock, formatSummary, strings } from './i18n'

const emit = defineEmits<{ open: [] }>()
const router = inject(routerKey, null)
const combat = useCombatStore()
const t = computed(() => strings[combat.locale])
const root = ref<HTMLElement>()
const toggle = ref<HTMLButtonElement>()
const actions = ref<HTMLDialogElement>()
const expanded = ref(false)
const entries = shallowRef<Entry[]>([])
const alias = ref<number>()
const accounts = computed(() => [...new Map(entries.value.map(row => [row.alias, row])).values()])
const visible = computed(() => remote ? entries.value.filter(row => row.alias === alias.value) : entries.value)
function owner(entry: Entry) {
  return entry.region && entry.alias ? Region[entry.region] + ' · ' + t.value.accountAlias + ' ' + entry.alias : region.value
}
const chosen = shallowRef<Entry>()
const confirming = ref(false)
const busy = ref(false)
const loading = ref(false)
const notice = ref<'' | 'queryFailed' | 'historyError' | 'notExported' | 'recordChanged' | 'exported'>('')
const session = computed(() => {
  const target = combat.live?.target
  return target && 'session' in target ? target.session : undefined
})
const region = computed(() => {
  const id = combat.live?.region
  return id === Region.TW || id === Region.JP ? Region[id] : '—'
})
const label = computed(() => region.value + ' · ' + t.value.source + ' ' + session.value?.source)
const title = computed(() => {
  if (combat.reviewError) return t.value[combat.reviewError]
  if (combat.saved) return (remote ? owner(combat.saved) + ' · ' : '') + date(combat.saved)
  if (session.value) return label.value
  return remote ? t.value.saved : t.value.noSource
})
const confirmed = computed(() => !!combat.live?.accountConfirmed)
const current = shallowRef<{ durationNs: string | null; damage: string | null; dps: number | null }>()
let revision = 0
let liveRevision = 0

function date(entry: Entry) {
  return new Date(Number(BigInt(entry.savedNs) / 1000000n)).toLocaleString(combat.locale, {
    year: '2-digit', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
  })
}

function metrics(duration?: string | null, damage?: string | null, dps?: number | null) {
  return [
    [t.value.battle, duration == null ? '—' : clock(BigInt(duration))],
    [t.value.damage, formatSummary(damage == null ? null : Number(damage), true, combat.locale)],
    [t.value.allDps, formatSummary(dps ?? null, true, combat.locale)],
  ]
}

// Even when reviewing a saved fight, the top row always describes the live
// session. Never substitute a saved or range-filtered total for this row.
async function loadCurrent(ticket: number) {
  const liveTicket = ++liveRevision
  const active = () => ticket === revision && liveTicket === liveRevision
  const target = combat.live?.target
  if (!target) return
  try {
    const { latestEncounter } = await combatClient.query({ target, limit: 1 })
    if (!latestEncounter || !active()) return
    const data = await combatClient.query({ target, encounter: latestEncounter, version: latestEncounter.version, limit: 1 })
    if (active() && data.analysis && data.stats)
      current.value = { durationNs: data.analysis.durationNs, damage: data.stats.damage, dps: data.stats.dps }
  } catch (error) {
    if (active() && error !== 'stale') notice.value = 'queryFailed'
  }
}

async function open() {
  if (expanded.value) return close()
  emit('open')
  expanded.value = true
  const ticket = ++revision
  void loadCurrent(ticket)
  if (remote || confirmed.value) await loadEntries(ticket)
}

async function loadEntries(ticket: number) {
  loading.value = true
  entries.value = []
  try {
    const rows = await combatClient.list(remote ? undefined : session.value)
    if (ticket !== revision) return
    entries.value = rows
    const saved = combat.saved
    alias.value = rows.find(r => r.alias === saved?.alias)?.alias ?? rows[0]?.alias
    if (saved && !rows.some(r => r.id === saved.id && r.version === saved.version &&
        r.region === saved.region && r.alias === saved.alias))
      combat.invalidateReview('stale')
    return rows
  } catch {
    if (ticket === revision) notice.value = 'queryFailed'
  } finally {
    if (ticket === revision) loading.value = false
  }
}

function dismiss() {
  actions.value?.close?.()
  chosen.value = undefined
  confirming.value = false
}

function close() {
  revision++
  dismiss()
  expanded.value = false
  loading.value = false
  busy.value = false
  notice.value = ''
  current.value = undefined
  entries.value = []
}

async function review(entry?: Entry) {
  close()
  toggle.value?.focus()
  await combat.review(entry)
  if (!combat.reviewError && combat.page && combat.saved?.id === entry?.id) void router?.push('/analysis')
}

async function more(entry: Entry) {
  chosen.value = entry
  await nextTick()
  actions.value?.showModal?.()
}

async function manage(remove: boolean) {
  if (!chosen.value || busy.value) return
  if (remove && !confirming.value) {
    confirming.value = true
    return
  }
  const { id, version } = chosen.value
  const ticket = revision
  busy.value = true
  try {
    const ok = remove ? await combatClient.remove(id, version) : await combatClient.exportNumbers(id, version)
    if (remove && ok && combat.saved?.id === id) {
      if (ticket === revision) close()
      void combat.review()
    }
    if (ticket !== revision) return
    if (!ok) {
      // A cancellation also returns false. Refresh before distinguishing it
      // from a revision that replaced the row while the dialog was open.
      const rows = await loadEntries(ticket)
      if (!rows || ticket !== revision) return
      notice.value = rows.some(row => row.id === id && row.version === version)
        ? (remove ? 'historyError' : 'notExported') : 'recordChanged'
    } else if (remove) {
      entries.value = entries.value.filter(row => row.id !== id)
      notice.value = ''
    } else notice.value = 'exported'
  } catch {
    if (ticket === revision) notice.value = 'historyError'
  } finally {
    if (ticket === revision) {
      busy.value = false
      dismiss()
    }
  }
}

function outside(event: Event) {
  if (expanded.value && !root.value?.contains(event.target as Node)) close()
}
function escape(event: KeyboardEvent) {
  if (!expanded.value || event.key !== 'Escape' || chosen.value) return
  close()
  toggle.value?.focus()
}
watch([() => targetKey(combat.live?.target), () => combat.live?.historyVisit, confirmed], () => {
  if (!remote) return close()
  current.value = undefined
  if (expanded.value) void loadCurrent(revision)
}, { flush: 'sync' })
watch(() => combat.reviewError, error => {
  if (!error) return
  if (!expanded.value) void open()
  else if (!loading.value && (remote || confirmed.value)) void loadEntries(revision)
}, { immediate: true, flush: 'sync' })
onMounted(() => {
  document.addEventListener('pointerdown', outside)
  document.addEventListener('keydown', escape)
})
onUnmounted(() => {
  close()
  document.removeEventListener('pointerdown', outside)
  document.removeEventListener('keydown', escape)
})
</script>

<template>
  <div ref="root" class="records" :class="{ remote }">
    <button ref="toggle" aria-controls="recordings" :aria-expanded="expanded" :disabled="!session && !remote" @click="open">
      <i v-if="!combat.saved && !combat.reviewError && combat.live && !combat.live.ended" class="recording" :aria-label="t.capturing" />
      <span>{{ title }}</span>
      <svg class="ml-auto" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="m6 9 6 6 6-6"/></svg>
    </button>
    <div v-if="expanded && (remote || session)" id="recordings">
      <h2 v-if="session">{{ t.thisSession }}<small>{{ region }} · {{ confirmed ? t.verified : t.sessionOnly }}</small></h2>
      <section v-if="session" class="now">
        <button class="review" data-testid="current-record" :aria-current="!combat.saved && !combat.reviewError" @click="review()">
          <b>{{ label }}</b><span class="go">{{ t.review }} ›</span>
          <small>{{ combat.live?.ended ? t.stopped : t.capturing }}</small>
          <span v-for="[key,val] in metrics(current?.durationNs,current?.damage,current?.dps)" :key="key">
            <small>{{ key }}</small>{{ val }}
          </span>
        </button>
      </section>
      <h2>{{ t.saved }}
        <select v-if="remote && accounts.length" v-model="alias" :aria-label="t.accountAlias">
          <option v-for="row in accounts" :key="row.alias" :value="row.alias">{{ owner(row) }}</option>
        </select>
        <span>{{ visible.length }}</span><small>{{ t.saveOrder }}</small></h2>
      <p v-if="combat.reviewError && !notice" role="status">{{ t[combat.reviewError] }}</p>
      <p v-if="notice" role="status">{{ t[notice] }}</p>
      <p v-if="loading">{{ t.loading }}</p>
      <p v-else-if="!entries.length && !notice">{{ remote || confirmed ? t.emptyHistory : t.sessionOnly }}</p>
      <section v-else-if="entries.length" class="saved">
        <div v-for="entry in visible" :key="entry.id" class="item">
          <button class="review" :aria-current="combat.saved?.id === entry.id" @click="review(entry)">
            <b>{{ date(entry) }}</b><span class="go">{{ t.replay }} ›</span>
            <small>{{ owner(entry) }} · {{ entry.complete ? t.saved : t.countsUnknown }}</small>
            <span v-for="[key,val] in metrics(String(BigInt(entry.endNs)-BigInt(entry.firstNs)),entry.damage,entry.dps)" :key="key">
              <small>{{ key }}</small>{{ val }}
            </span>
          </button>
          <button v-if="!remote" class="more" :aria-label="t.more" @click="more(entry)">•••</button>
        </div>
      </section>
      <dialog v-if="chosen" ref="actions" :aria-label="t.more" @cancel.prevent="dismiss">
        <strong>{{ date(chosen) }}</strong>
        <button :disabled="busy" class="export" @click="manage(false)">{{ t.exportCsv }}</button>
        <button :disabled="busy" class="remove" @click="manage(true)">{{ confirming ? t.confirmRemove : t.remove }}</button>
        <button :disabled="busy" @click="dismiss">{{ t.cancel }}</button>
      </dialog>
    </div>
  </div>
</template>

<style scoped>
.records { min-width:0; flex:1; position:relative }
.records > button { background:var(--colors-stone-800); border:1px solid var(--colors-stone-700); padding:4px 8px; border-radius:5px; display:flex; align-items:center; gap:6px; max-width:100%; font-weight:600; min-width:min(260px,100%) }
.records > button span { overflow:hidden; text-overflow:ellipsis; white-space:nowrap }
.records svg { flex:none }
.recording { background:#fb7185; border-radius:100%; width:7px; height:7px; flex:none; box-shadow:0 0 0 3px #fb71852b }
#recordings { position:absolute; top:calc(100% + 6px); left:0; width:min(408px,calc(100vw - 16px)); height:min(584px,calc(100dvh - 80px)); background:var(--colors-stone-950); box-shadow:0 12px 44px #000b; border:1px solid var(--colors-stone-600); border-radius:8px; padding:0 8px 8px; overflow:auto; overscroll-behavior:contain; scrollbar-width:thin; font-size:13px }
h2 { display:flex; gap:10px; align-items:center; font-size:14px; font-weight:600; margin:10px 0 7px }
select { background:var(--colors-stone-800); min-width:0; padding:4px; border-radius:4px }
h2 span { border-radius:5px; background:var(--colors-stone-800); padding:1px 7px }
small, h2 span, p { font-weight:400; color:var(--colors-stone-400) }
small { display:block; font-size:11px; margin-left:auto }
section { background:var(--colors-stone-900); border:1px solid var(--colors-stone-700); border-radius:6px; overflow:hidden }
.now { border-left:3px solid var(--colors-yellow-400) }
.item, .now { position:relative }
.saved [aria-current=true] { background:#332c1b }
.item + .item { border-top:1px solid var(--colors-stone-700) }
.review { display:grid; width:100%; grid-template-columns:repeat(3,minmax(0,1fr)); text-align:left; padding:9px 10px; gap:2px 8px; overflow-wrap:anywhere }
.review b, .review > small { grid-column:1/-1; margin:0 102px 0 0 }
.review > span:not(.go) { font-size:14px; margin-top:6px }
.review > span:nth-last-child(2) { text-align:center }
.review > span:last-child { text-align:right }
.go, .more { position:absolute; top:10px; right:8px; padding:4px 7px }
.go { color:var(--colors-yellow-400); border-radius:5px; border:1px solid #806c22; font-size:12px }
.saved .go { right:46px }
.now .go { color:var(--colors-stone-900); background:var(--colors-yellow-400); font-weight:700 }
dialog { margin:auto; width:min(280px,95vw); padding:16px; background:var(--colors-stone-900); color:inherit; border:1px solid var(--colors-stone-600); border-radius:8px }
dialog button { display:block; width:100%; border-radius:5px; border:1px solid var(--colors-stone-600); margin-top:8px; padding:7px }
dialog::backdrop { background:#000a }
@media(max-width:730px) {
  .records > button { width:100%; font-size:12px }
  #recordings { position:fixed; left:8px; top:38px; height:min(610px,calc(100dvh - 56px)) }
}
@media(max-width:600px) {
  .remote #recordings { top:68px; height:min(610px,calc(100dvh - 76px)) }
}
</style>
