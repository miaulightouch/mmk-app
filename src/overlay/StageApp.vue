<script setup lang="ts">
// The page of the one window over the game (src-tauri/src/overlay.rs makes the window, as big as the game's drawing
// area): every panel the settings ask for, each where it was placed (StagePanel.vue). The window lets the mouse through
// but where this page says a panel takes it: all of a panel being placed, and what a pinned one marks with
// `data-overlay-hit`. The panels that show the game's view go while the game is not in front,
// and the ranking set to show only in a fight goes when the fight is over.
import { type Component, computed, onMounted, onUnmounted, provide, ref, shallowRef, useTemplateRef } from 'vue'
import { api, listen } from '@/lib/backend'
import type { OverlayConfig, StageView } from '@/types'
import AlteringApp from './AlteringApp.vue'
import MeterApp from './MeterApp.vue'
import MinimapApp from './MinimapApp.vue'
import OverlayApp from './OverlayApp.vue'
import StagePanel from './StagePanel.vue'
import { PANELS, STAGE, showsNow } from './stage'

const PAGES: Record<(typeof PANELS)[number]['widget'], Component> = {
  notice: OverlayApp,
  minimap: MinimapApp,
  meter: MeterApp,
  altering: AlteringApp,
}

const config = ref<OverlayConfig | null>(null)
let done = () => {}
const loaded = new Promise<void>((r) => (done = r))
provide(STAGE, { config, loaded })

/** The game is in front, and the window's height in pixels as the app tells it (0: not told). */
const front = ref(true)
/** A fight is going on, as the app tells it. */
const combat = ref(false)
const heightPx = ref(0)
/** The drawing area: css pixels, and its height in pixels. */
const size = shallowRef({ w: 0, h: 0, px: 0 })
const resized = () =>
  (size.value = {
    w: window.innerWidth,
    h: window.innerHeight,
    px: heightPx.value || Math.round(window.innerHeight * devicePixelRatio),
  })
resized()
function onStage(s: StageView) {
  front.value = s.front
  combat.value = s.combat
  heightPx.value = s.height
  resized()
}

const shown = computed(() => {
  const c = config.value
  if (!c) return []
  return PANELS.filter((p) => showsNow(c, p, { front: front.value, combat: combat.value }))
})

/** What takes the mouse, as last told to the app. */
const root = useTemplateRef<HTMLElement>('root')
let told = ''
let holding = false
let pending = 0
function hits() {
  pending = 0
  const rects: Array<[number, number, number, number]> = []
  const add = (e: Element) => {
    const r = e.getBoundingClientRect()
    if (r.width > 0 && r.height > 0) rects.push([r.x, r.y, r.width, r.height])
  }
  for (const p of root.value?.querySelectorAll('[data-panel]') ?? []) {
    if (p.hasAttribute('data-pinned')) p.querySelectorAll('[data-overlay-hit]').forEach(add)
    else add(p)
  }
  const now = JSON.stringify([rects, holding])
  if (now !== told) {
    told = now
    void api.overlayHits(rects, holding)
  }
}
// Not an animation frame: a window the browser counts as hidden or covered may get none for a while.
const later = () => (pending ||= window.setTimeout(hits))
function hold(on: boolean) {
  holding = on
  hits()
}

async function read() {
  config.value = (await api.getConfig()).overlay
  later()
}

const stops: Array<() => void> = []
const changes = new MutationObserver(later)
onMounted(async () => {
  window.addEventListener('resize', resized)
  stops.push(() => window.removeEventListener('resize', resized))
  stops.push(await listen('overlay', () => void read()))
  stops.push(await listen<StageView>('stage', onStage))
  onStage(await api.overlayStage())
  await read()
  done()
  if (root.value) changes.observe(root.value, { subtree: true, childList: true, attributes: true, characterData: true })
})
onUnmounted(() => {
  stops.forEach((s) => s())
  changes.disconnect()
  clearTimeout(pending)
})
</script>

<template>
  <div ref="root" data-stage fixed inset-0 overflow-hidden>
    <StagePanel v-for="p in shown" :key="p.widget" :widget="p.widget" :corner="p.corner" :size @hold="hold">
      <component :is="PAGES[p.widget]" />
    </StagePanel>
  </div>
</template>
