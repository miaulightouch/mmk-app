<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { strings } from '../combat/i18n'
import { Region } from '../proto/gen/mmk_pb'
import { connected, invoke, remote } from '../remote'
import { useCoreStore } from '../stores/core'
import { useSettingsStore } from '../stores/settings'
import { characterText } from './characterText'
import RemoteDevices from './RemoteDevices.vue'

const core = useCoreStore()
const { character } = core
const settings = useSettingsStore()
const locale = computed(() => settings.locale)
const labels = computed(() => characterText[locale.value])
const text = computed(() => ({
  'zh-TW': {
    scope: '本次來源最近 100 則，最新在上。即時擷取確認帳號後，新訊息會儲存在本機。',
    history: '帳號歷史', session: '返回本次', saved: '本服、本帳號歷次保存的公會訊息，最新在上。',
    submit: '查詢', older: '載入更早的訊息', loading: '讀取中…', error: '無法讀取歷史，請確認帳號後重試。',
    noAccounts: '尚無已保存的公會訊息。', unavailable: '無法讀取公會歷史，請稍後重試。',
    date: '擷取日期（本機時區）', all: '全部日期', search: '搜尋發言者或訊息', clear: '清除篩選',
    empty: '本次尚未收到公會訊息。', none: '沒有符合篩選條件的訊息。',
  },
  ja: {
    scope: '今回の最新 100 件を新しい順に表示します。ライブ取得でアカウントを確認後、新着分を端末に保存します。',
    history: 'アカウント履歴', session: '今回の表示に戻る', saved: 'このサーバーとアカウントで保存したメッセージを新しい順に表示します。',
    submit: '検索', older: '以前のメッセージを読み込む', loading: '読み込み中…', error: '履歴を読み込めません。アカウントの確認後に再試行してください。',
    noAccounts: '保存されたギルドメッセージはありません。', unavailable: 'ギルド履歴を読み込めません。後でもう一度お試しください。',
    date: '記録日（現地時間）', all: 'すべての日付', search: '発言者やメッセージを検索', clear: '絞り込みを解除',
    empty: '今回のギルドメッセージはまだありません。', none: '条件に一致するメッセージがありません。',
  },
  en: {
    scope: 'Last 100 messages this session, newest first. Live capture saves new messages locally after account confirmation.',
    history: 'Account history', session: 'Back to this session', saved: 'Saved messages for this region and account, newest first.',
    submit: 'Search', older: 'Load older messages', loading: 'Loading…', error: 'Could not read history. Retry after account confirmation.',
    noAccounts: 'No saved guild messages.', unavailable: 'Could not read guild history. Try again later.',
    date: 'Capture date (local time)', all: 'All dates', search: 'Search sender or message', clear: 'Clear filters',
    empty: 'No guild messages received this session.', none: 'No matching messages.',
  },
})[locale.value])

const day = ref('')
const query = ref('')
function clearFilters() {
  query.value = ''
  day.value = ''
}
interface Account { region: Region, alias: number }
const accounts = ref<Account[]>([])
const alias = ref<number>()
const selected = computed(() => accounts.value.find(account => account.alias === alias.value))

interface Page { rows: { ms: number, text: string }[], before?: string }
const history = ref(false)
const saved = ref<Page['rows']>([])
const before = ref<string>()
const status = ref<'loading' | 'error' | 'ready'>()
let revision = 0

const visit = computed(() => !remote && core.liveMode && core.combatFacts.sourceActive &&
  character.region === Region[core.region] && character.accountKnown && !character.ended
  ? character.guildVisit : undefined)

function resetResults() {
  revision++
  status.value = undefined
  saved.value = []
  before.value = undefined
}
function closeHistory() {
  if (!history.value) return
  history.value = false
  accounts.value = []
  alias.value = undefined
  resetResults()
  clearFilters()
}
// A live snapshot does not change the authority for a remote archive.
const session = [() => core.combatFacts.processGeneration, () => core.combatFacts.sourceGeneration,
  () => character.guildSession]
watch(session, () => { if (!history.value) clearFilters() })
if (remote) {
  watch(connected, online => { if (!online) closeHistory() }, { flush: 'sync' })
} else {
  watch([visit, ...session], closeHistory, { flush: 'sync' })
}
onUnmounted(closeHistory)
watch([day, query], resetResults, { flush: 'sync' })

function datesForSearch() {
  if (!day.value) return {}
  const date = new Date(day.value + 'T00:00:00')
  const start = date.getTime()
  date.setDate(date.getDate() + 1)
  return { start, end: date.getTime() }
}
async function openHistory() {
  clearFilters()
  history.value = true
  if (remote) {
    const ticket = ++revision
    status.value = 'loading'
    try {
      const list = await invoke<Account[]>('guild_accounts')
      if (ticket !== revision) return
      accounts.value = list
      alias.value = list[0]?.alias
      if (!selected.value) {
        status.value = 'ready'
        return
      }
    } catch {
      if (ticket === revision) status.value = 'error'
      return
    }
  }
  await load()
}

async function load(older = false) {
  if (remote ? !selected.value || !connected.value : !visit.value) return
  if (!older) resetResults()
  const ticket = ++revision
  status.value = 'loading'
  const scope = remote ? selected.value : {
    source: { process: String(core.combatFacts.processGeneration), source: String(core.combatFacts.sourceGeneration) },
    visit: String(visit.value),
  }
  try {
    const page = await invoke<Page>(remote ? 'guild_page' : 'guild_history', { request: {
      ...scope, ...datesForSearch(), search: query.value.trim(), before: before.value,
    } })
    if (ticket !== revision) return
    saved.value = [...saved.value, ...page.rows]
    before.value = page.before
    status.value = 'ready'
  } catch {
    if (ticket !== revision) return
    resetResults()
    status.value = 'error'
  }
}

const clock = computed(() => new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'medium' }))
const rows = computed(() => (history.value ? saved.value : [...character.guildLines].reverse()).map(({ ms, text }) => {
  const date = new Date(Number(ms))
  const valid = Number.isFinite(date.getTime())
  const day = valid ? [date.getFullYear(), date.getMonth() + 1, date.getDate()]
    .map(n => String(n).padStart(2, '0')).join('-') : ''
  return { day, text, date: valid ? date : undefined }
}))
// Keep a selected date visible if the last matching line falls out of the window.
const dates = computed(() => [...new Set([...rows.value.map(row => row.day), day.value].filter(Boolean))].sort().reverse())
const matches = computed(() => {
  if (history.value) return rows.value
  const needle = query.value.trim().toLowerCase()
  return rows.value.filter(row => (!day.value || day.value === row.day) && row.text.toLowerCase().includes(needle))
})
</script>

<template>
  <main :lang="locale">
    <article>
      <header>
        <nav>
          <RouterLink to="/" :aria-label="labels.home">MMK</RouterLink>
          <RouterLink to="/character">{{ labels.title }}</RouterLink>
        </nav>
        <RemoteDevices v-if="remote" :locale="locale" />
        <span v-if="!remote || !history">
          {{ character.region === Region.TW ? labels.tw : character.region === Region.JP ? labels.jp : labels.unknown }}
          · {{ core.sourceFailed ? labels.failed : character.ended ? labels.ended : core.combatFacts.sourceActive ? labels.active : labels.idle }}
        </span>
      </header>
      <section>
        <h1>{{ strings[locale].guild }}</h1>
        <p>{{ history ? text.saved : text.scope }}</p>
        <button v-if="remote ? connected : visit" aria-controls="guild-history" :aria-expanded="history"
          @click="history ? closeHistory() : openHistory()">{{ history ? text.session : text.history }}</button>
        <p v-if="!history && !character.confirmed" class="empty">{{ character.ended ? labels.endedReason : labels.waiting }}</p>
        <template v-else>
          <p v-if="!history && !character.accountKnown">{{ labels.temporary }}</p>
          <p v-if="!history && !rows.length" class="empty">{{ text.empty }}</p>
          <p v-else-if="remote && history && !selected" role="status">
            {{ status === 'error' ? text.unavailable : status === 'loading' ? text.loading : text.noAccounts }}
          </p>
          <div v-else id="guild-history">
            <label v-if="remote && history && accounts.length" class="account">
              {{ strings[locale].accountAlias }}
              <select v-model="alias" @change="clearFilters(); load()">
                <option v-for="row in accounts" :key="row.alias" :value="row.alias">
                  {{ Region[row.region] }} · {{ strings[locale].accountAlias }} {{ row.alias }}
                </option>
              </select>
            </label>
            <form class="filters" @submit.prevent="history && load()">
              <label>{{ text.date }}
                <input v-if="history" v-model="day" type="date" />
                <select v-else v-model="day">
                  <option value="">{{ text.all }}</option>
                  <option v-for="date in dates" :key="date">{{ date }}</option>
                </select>
              </label>
              <label>{{ text.search }}
                <input v-model="query" type="search" autocomplete="off" spellcheck="false" />
              </label>
              <button v-if="history" :disabled="status === 'loading'" type="submit">{{ text.submit }}</button>
              <button v-else type="button" :disabled="!day && !query" @click="clearFilters">{{ text.clear }}</button>
            </form>
            <button v-if="history && (day || query)" @click="clearFilters(); load()">{{ text.clear }}</button>
            <p v-if="!history" role="status">{{ matches.length }} / {{ rows.length }}</p>
            <p v-else-if="status && status !== 'ready'" role="status">{{ remote && status === 'error' ? text.unavailable : text[status] }}</p>
            <ol v-if="matches.length">
              <li v-for="(line, i) in matches" :key="i">
                <time v-if="line.date" :datetime="line.date.toISOString()">{{ clock.format(line.date) }}</time>
                <span v-else>{{ labels.unknown }}</span>
                <bdi dir="auto">{{ line.text }}</bdi>
              </li>
            </ol>
            <p v-else-if="!history || status === 'ready'" class="empty">{{ text.none }}</p>
            <button v-if="before" :disabled="status === 'loading'" @click="load(true)">{{ text.older }}</button>
          </div>
        </template>
      </section>
    </article>
  </main>
</template>

<style scoped>
main {
  min-height: 100dvh; padding: clamp(12px, 4vh, 48px) 4%;
  background: #100f0d; color: #f5ead7; color-scheme: dark;
  font: 16px/1.6 "Segoe UI", "Microsoft JhengHei", sans-serif;
  overflow-wrap: anywhere;
}
article { max-width: 820px; margin: auto; background: #1c1915; border: 1px solid #514432; border-radius: 14px }
header, nav { display: flex; align-items: center; gap: 6px 18px; flex-wrap: wrap }
header { justify-content: space-between; padding: 16px 5%; background: #161411; font-size: 14px; border-radius: 14px 14px 0 0 }
a { color: #ecc887; text-decoration: underline; text-underline-offset: 4px }
section { padding: 24px 5% }
h1 { font-size: 24px; font-weight: 700; margin-bottom: 6px }
p, time { color: #ccbeaa; font-size: 14px }
.filters { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: end; gap: 12px; margin: 20px 0 12px }
.account { margin-top: 12px }
label { display: grid; gap: 6px; color: #ecc887; font-size: 14px }
input, select, button {
  min-width: 0; background: #100f0d; color: #f5ead7; border: 1px solid #726047;
  border-radius: 6px; padding: 6px 10px; height: 42px; font-size: 16px;
}
button { cursor: pointer; color: #ecc887; background: #33291e }
button:disabled { opacity: .55; cursor: default }
.empty { padding: 28px 0; text-align: center }
ol { margin-top: 10px }
li { display: grid; gap: 4px; border-top: 1px solid #514432; padding: 12px 0 }
time { font-variant-numeric: tabular-nums }
bdi { white-space: pre-wrap }
@media (max-width: 610px) { .filters { grid-template-columns: minmax(0, 1fr) } }
</style>
