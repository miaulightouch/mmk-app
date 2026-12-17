<script setup lang="ts">
import {remote,admin} from '../remote'
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { useCombatStore } from '../stores/combat'
import { sharingText } from '../views/sharingText'
import { characterText } from '../views/characterText'
import { strings } from './i18n'
import HistoryMenu from './HistoryMenu.vue'
import Playback from './Playback.vue'

defineProps<{ analysis?: boolean, settings?: boolean }>()
import { screenWake } from '../screenWake'
const { enabled, active, failed, toggle } = screenWake
const combat = useCombatStore()
const open = ref(false)
const text = computed(() => strings[combat.locale])
const links = [
  ['settings', '/settings', 'M4 6h16M4 12h16M4 18h16M8 3v6m8 0v6M9 15v6'],
  ['live', '/', 'M2 12h5l3-9 4 18 3-9h5'],
  ['analysis', '/analysis', 'M4 20V9h3v11zM11 20V4h3v16zM18 20v-7h3v7z'],
  ['diagnostics', '/diagnostics', 'M2 4h20v16H2zM6 9l3 3-3 3m6 0h5'],
] as const
</script>

<template>
  <div class="shell text-stone-100 bg-stone-950" :class="{ open, analysis }" :lang="combat.locale" @keydown.esc="open = false">
    <header class="bg-stone-900">
      <button :aria-label="text.sidebar" aria-controls="sidebar" :aria-expanded="open" @click="open = !open">
        <svg width="18" height="18" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
          <path fill-rule="evenodd" d="M1 2h14v12H1zM2 3v10h3V3zm4 0v10h8V3z"/>
          <path v-if="open" data-testid="sidebar-fill" d="M2 3h3v10H2z"/>
        </svg>
      </button>
      <svg width="25" viewBox="0 0 36 32" role="img">
        <title>MMK</title>
        <path class="fill-yellow-400" d="M0 27 10 4h6l3 11-4 8-3-10-6 14Z"/>
        <path class="fill-yellow-200" d="M16 27 26 4h5l5 23h-6l-3-13-5 13Z"/>
      </svg>
      <RouterLink to="/character" class="text-yellow-300" :aria-label="characterText[combat.locale].title">
        {{ text.character }}
      </RouterLink>
      <button v-if="remote" class="awake" :aria-pressed="enabled" @click="toggle"><span aria-hidden="true">{{ active ? '✓' : enabled ? '…' : '' }}</span>{{ sharingText[combat.locale].awake }}</button>
      <RouterLink to="/content" class="text-yellow-300">{{ text.lookup }}</RouterLink>
      <HistoryMenu v-if="!settings" @open="open = false" />
      <slot name="header" />
    </header>
    <aside v-if="remote && failed" role="status" class="wake-error">{{ sharingText[combat.locale].wakeFailed }} <button type="button" @click="failed = false">×</button></aside>
    <button v-if="open" class="veil" :aria-label="text.sidebar" @click="open = false"/>
    <nav id="sidebar" class="bg-stone-900">
      <RouterLink v-for="[label, to, path] in links.filter(([name]) => !remote || (name !== 'diagnostics' && (name !== 'settings'|| admin)))"
                 :key="label" :to="to" :title="text[label]" :aria-label="text[label]"
                 exact-active-class="active" @click="open = false">
        <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor"
             stroke-width="1.7" stroke-linejoin="round" aria-hidden="true"><path :d="path"/></svg>
        <span v-if="open">{{ text[label] }}</span>
      </RouterLink>
    </nav>
    <main>
      <div class="scroll" tabindex="0"><slot/></div>
      <Playback v-if="!settings" />
    </main>
  </div>
</template>

<style scoped>
.shell {
  --top: 36px; --side: 4px; --gap: 4px; --pad: 6px; --small: 11px; --rail: 49px;
  display: grid; grid-template-columns: var(--rail) minmax(0,1fr); grid-template-rows: var(--top) minmax(0,1fr);
  height: 100dvh; overflow: hidden; font: 13px/1.4 "Segoe UI", "Microsoft JhengHei", system-ui, sans-serif;
  font-variant-numeric: tabular-nums; color-scheme: dark
}
.shell.open { --rail: 180px }
.shell :deep(button:enabled), .shell :deep(select) { cursor: pointer }
.shell :deep(button:disabled) { opacity: .48 }
.shell :deep(button:enabled:hover), nav a:hover { filter: brightness(1.25); background-color: var(--colors-stone-700) }
header, nav { border: 0 solid var(--colors-stone-700) }
header { position: relative; z-index: 4; grid-column: 1 / -1; display: flex; align-items: center; padding-right: var(--side); gap: var(--gap); border-bottom-width: 1px }
.wake-error { position: absolute; top: 4rem; right: 1rem; z-index: 20; max-width: 80%; padding: .75rem; background: #352817; color: #ffd879 }
header > .awake { width: auto; margin-right: 0 }
@media(max-width:480px) {
  header > a, header > .awake { font-size: var(--small); white-space: nowrap }
  header > svg { display: none }
}
header > button { width: var(--top); height: 100%; display: grid; place-items: center; margin-right: calc(0px - var(--gap)) }
nav { border-right-width: 1px; z-index: 3; padding-top: 5px }
nav > * { display: flex; align-items: center; width: 100%; height: 44px; gap: 12px; border-left: 2px solid transparent; padding-left: 12px; color: var(--colors-stone-400) }
nav .active { border-color: var(--colors-yellow-400); color: var(--colors-stone-100); background: var(--colors-stone-800) }
main { display: grid; grid-template-rows: minmax(0,1fr) auto auto; min-width: 0; grid-column: 2 }
.scroll { display: flex; flex-direction: column; min-height: 0; overflow: auto; gap: var(--gap); padding: var(--gap) var(--side); scrollbar-width: thin; scrollbar-color: var(--colors-stone-700) transparent }
.veil { display: none }
@media (max-width: 900px) {
  .shell, .shell.open { --rail: 0px }
  nav { display: none }
  .open nav { display: block; position: fixed; inset: var(--top) auto 0 0; width: 180px }
  .veil { display: block; position: fixed; inset: var(--top) 0 0; z-index: 2; background: rgb(0 0 0 / .52) }
}
@media (min-width: 768px) and (min-height: 600px) {
  .shell { --top: 46px; --side: 10px; --pad: 10px; --gap: 8px; --small: 12px; font-size: 14px }
}
@media (min-width: 1280px) and (min-height: 600px), (min-width: 768px) and (min-height: 1024px) {
  .shell { --top: 52px; --side: 14px; --pad: 14px; --gap: 12px; --small: 13px; font-size: 15px }
}
@media (min-width: 1600px) and (min-height: 860px) {
  .shell { --top: 56px; --side: 18px; --pad: 18px; --gap: 16px; --small: 14px; font-size: 16px }
}
.shell.analysis { --gap: clamp(4px,1.15vh,14px); --pad: clamp(6px,1vw,18px) }
.shell.analysis .scroll { overflow:hidden }
@media(max-width:730px) and (min-height:541px) {
  .shell.analysis { --top:66px; --gap:5px }
  .analysis header { flex-wrap:wrap }
  .analysis header > button { height:32px }
}
@media(max-height:540px) {
  .shell.analysis { --gap:4px; --top:32px; --small:10px; font-size:11px }
  .analysis :deep(.transport), .analysis :deep(footer) { padding-block:2px }
}
@media(max-height:715px) and (min-height:541px) {
  .shell.analysis { --gap:4px }
}
</style>
