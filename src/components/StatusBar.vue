<script setup lang="ts">
// Capture state, packet loss, latency and resource use. An error's reason is shown in the bar itself;
// a tap on the bar opens what each number means and its breakdown (Reka UI Popover: touch screens have no hover).
import { computed } from 'vue'
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui'
import { fmt } from '@/lib/format'
import { host, N, t, type Key } from '@/lib/i18n'
import { dismissProblems, problems } from '@/lib/report'
import { useAppStore } from '@/stores/app'
import { useNamesStore } from '@/stores/names'
import type { EngineState, WarningKind } from '@/types'

const app = useAppStore()
const s = computed(() => app.status)
const loss = computed(() => (s.value.dropped || 0) + (s.value.gaps || 0))
const latency = computed(() =>
  s.value.latencyMaxMs ? `${s.value.latencyAvgMs!.toFixed(1)} / ${s.value.latencyMaxMs.toFixed(1)} ms` : '—',
)
const u = computed(() => s.value.usage)
const WARN_TEXT: Record<WarningKind, Key> = {
  recording: N('status.warnRecording'),
  stalled: N('status.warnStalled'),
  unreadable: N('status.warnUnreadable'),
  drifted: N('status.warnDrifted'),
}
/** What is wrong while capturing goes on, in words. */
const warnings = computed(() => (s.value.warnings ?? []).map((w) => t(WARN_TEXT[w.kind], { detail: w.detail })))
/** The latest failure of something the user asked for (`report(where, { show: true })`), until dismissed. */
const problem = computed(() => problems.value.at(-1))
/** What it says: "failed:" and the error as it came (a host's error key read in the language shown). */
const problemText = computed(() => problem.value && t('status.actionFailed', { message: host(problem.value.message) }))
const names = useNamesStore()
/** The kinds of game data `GameData.unread_start_rows` names, in the UI's words. */
const UNREAD_KIND: Record<string, Key> = {
  abyss_schedule: N('status.unreadKind.abyssSchedule'),
  abyss_season: N('status.unreadKind.abyssSeason'),
  altering: N('status.unreadKind.altering'),
  cash_shop: N('status.unreadKind.cashShop'),
  crafting_recipe: N('status.unreadKind.craftingRecipe'),
  daily_mission: N('status.unreadKind.dailyMission'),
  enchant_scroll: N('status.unreadKind.enchantScroll'),
  equipment: N('status.unreadKind.equipment'),
  part_time_job: N('status.unreadKind.partTimeJob'),
  pet: N('status.unreadKind.pet'),
  raid_schedule: N('status.unreadKind.raidSchedule'),
  rune: N('status.unreadKind.rune'),
  rune_season: N('status.unreadKind.runeSeason'),
  shop_product: N('status.unreadKind.shopProduct'),
  shop_tab: N('status.unreadKind.shopTab'),
  skill_slot: N('status.unreadKind.skillSlot'),
  socketable: N('status.unreadKind.socketable'),
}
/** The kinds of game data whose entries' opening times were not all read ("kind ×n"), a kind this build has no
 *  words for as "other"; empty: all read. */
const unreadStart = computed(() => {
  const by = new Map<string, number>()
  for (const [kind, n] of Object.entries(names.names.unreadStartRows ?? {})) {
    const label = UNREAD_KIND[kind] ? t(UNREAD_KIND[kind]) : t('status.unreadKind.other')
    by.set(label, (by.get(label) ?? 0) + n)
  }
  const other = t('status.unreadKind.other')
  return [...by]
    .sort(([a], [b]) => (a === other ? 1 : b === other ? -1 : a.localeCompare(b)))
    .map(([label, n]) => t('common.countOf', { name: label, n: fmt(n) }))
    .join(t('common.listSeparator'))
})

const STATE_TEXT: Record<EngineState, Key> = { idle: N('status.notStarted'), waiting: N('status.waitingGame'), live: N('status.capturing'), error: N('status.error') }
const stateText = computed(() =>
  s.value.state === 'waiting' && s.value.source ? host(s.value.source) : t(STATE_TEXT[s.value.state]),
)
const detail = computed(() => host((s.value.state === 'error' ? s.value.error : s.value.state === 'waiting' ? '' : s.value.source) || ''))
const stateTitle = computed(() => stateText.value + (detail.value ? `${t('common.colon')}${detail.value}` : ''))
const DOT: Record<EngineState, string> = { idle: 'bg-muted', waiting: 'bg-warn', live: 'bg-good ring-3 ring-good/20', error: 'bg-bad' }

const LOSS_TEXT = computed(() => t('status.lossTip'))
const LATENCY_TEXT = computed(() => t('status.latencyTip'))
const cpuText = computed(() => u.value && t('status.cpu', { app: u.value.appCpu.toFixed(1), ui: u.value.webviewCpu.toFixed(1) }))
const ramText = computed(() => u.value && t('status.memory', { app: u.value.appMb.toFixed(0), ui: u.value.webviewMb.toFixed(0) }))
/** What the details list: each number and what it means. */
/** The character whose account's data is shown and kept (each account has its own: fights, progress, guild chat…). */
const profileName = computed(() => (s.value.profile?.known && s.value.profile.name) || '')
const rows = computed(() => {
  const out: [string, string][] = [[t('status.status'), stateTitle.value]]
  if (profileName.value) out.push([t('status.account'), profileName.value])
  for (const w of warnings.value) out.push([t('status.status'), w])
  if (loss.value) out.push([t('status.packetLoss'), LOSS_TEXT.value])
  if (s.value.unreadable) out.push([t('status.unreadable'), String(s.value.unreadable)])
  if (s.value.coreResets) out.push([t('status.status'), t('status.coreResetsTip', { n: fmt(s.value.coreResets) })])
  out.push([t('status.captureLatency'), `${LATENCY_TEXT.value}${t('common.colon')}${latency.value}`])
  if (unreadStart.value) out.push([t('status.gameData'), t('status.unreadStart', { kinds: unreadStart.value })])
  if (u.value) out.push(['CPU', cpuText.value!], ['RAM', ramText.value!])
  return out
})
</script>

<template>
  <!-- What the user asked for and failed: shown until dismissed (src/lib/report.ts). Above the bar, not in it: the bar
       is one button. -->
  <div
    v-if="problem"
    class="max-sm:px-2"
    role="alert"
    data-problem
    flex
    items-center
    gap-2
    px-3
    py-1
    bg-bad
    text-on-bad
    text-xs
  >
    <span shrink-0 aria-hidden="true">⚠</span>
    <span min-w-0 wrap-anywhere>{{ problemText }}</span>
    <button type="button" class="btn" ml-auto shrink-0 px-2 py-0 @click="dismissProblems">
      {{ t('common.close') }}
    </button>
  </div>
  <!-- Whose game is read is not known: nothing else is shown, only this, until it is (what is made waits meanwhile,
       and goes to that account's data then). Whole, on a second line if need be: it is the one thing to read here. -->
  <footer
    v-if="s.unidentified"
    class="statusbar max-sm:px-2 short:py-0.5"
    role="alert"
    data-unidentified
    flex items-center gap-2 px-3 py-1 bg-warn text-on-warn text-xs font-bold
  >
    <span shrink-0 aria-hidden="true">⚠</span>
    <span min-w-0>{{ t('status.noCharacterWarning') }}</span>
  </footer>
  <PopoverRoot v-else>
    <PopoverTrigger as-child>
      <footer
        class="statusbar @container max-sm:(gap-3 px-2) short:py-0.5"
        role="button"
        tabindex="0"
        :aria-label="t('status.barTitle')"
        flex items-center gap-4 px-3 py-1 bg-panel border-t border-line text-xs text-muted whitespace-nowrap cursor-pointer
        @keydown.enter.space.prevent="($event.currentTarget as HTMLElement).click()"
      >
        <span inline-flex items-center gap-1 shrink-0 text-text :title="stateTitle"><span size-2 rounded-full :class="DOT[s.state]"></span>{{ stateText }}</span>
        <span v-if="profileName" min-w-0 truncate text-text data-account>{{ profileName }}</span>
        <span v-if="s.state === 'error' && s.error" min-w-0 truncate text-bad>{{ host(s.error) }}</span>
        <span v-for="w in warnings" :key="w" min-w-0 truncate text-warn font-bold data-warning :title="w">⚠ {{ w }}</span>
        <span v-if="s.coreResets" class="text-warn" shrink-0 data-core-resets :title="t('status.coreResetsTip', { n: fmt(s.coreResets) })">⚠ {{ t('status.coreResets', { n: fmt(s.coreResets) }) }}</span>
        <span v-if="unreadStart" class="text-warn" shrink-0 data-unread-start :title="t('status.unreadStart', { kinds: unreadStart })">⚠ {{ t('status.unreadStartShort') }}</span>
        <span v-if="loss" :title="LOSS_TEXT">
          {{ t('status.packetLoss') }} <b font-mono font-medium text-text>{{ fmt(s.dropped || 0) }} / {{ fmt(s.gaps || 0) }}</b>
        </span>
        <!-- Never a second line: a long latency is cut short, and the narrowest bars leave it out. -->
        <span min-w-0 truncate class="@max-sm:hidden" :title="LATENCY_TEXT">{{ t('status.captureLatency') }} <b font-mono font-medium text-text>{{ latency }}</b></span>
        <!-- CPU and RAM stay at the right end. -->
        <span flex gap-4 max-sm:gap-3 ml-auto shrink-0>
          <span :title="cpuText">CPU <b font-mono font-medium text-text>{{ u ? `${(u.appCpu + u.webviewCpu).toFixed(1)}%` : '—' }}</b></span>
          <span :title="ramText">RAM <b font-mono font-medium text-text>{{ u ? `${(u.appMb + u.webviewMb).toFixed(0)} MB` : '—' }}</b></span>
        </span>
      </footer>
    </PopoverTrigger>
    <PopoverPortal>
      <PopoverContent side="top" align="start" :side-offset="4" :collision-padding="8" class="pop" z-50 px-3 py-2 w-lg style="max-width: var(--reka-popover-content-available-width)">
        <dl grid gap-1>
          <div v-for="r in rows" :key="r[0]" flex gap-3><dt w-14 shrink-0 text-muted>{{ r[0] }}</dt><dd text-text wrap-anywhere>{{ r[1] }}</dd></div>
        </dl>
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>
