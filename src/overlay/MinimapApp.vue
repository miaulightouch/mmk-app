<script setup lang="ts">
// The minimap's panel over the game (on StageApp.vue's page): marks over the game's own
// minimap, which it is placed on. Drawn from where we are (the centre) and where our party and the chests and orbs in view
// are (src-tauri/src/map.rs): north up, a metre as far as the setting's radius says the circle reaches; one beyond it sits
// on its edge, the way it is from us. Not pinned: a ring to line it up with the game's, a handle under it, a pin button.
// Pinned: only the marks, and the mouse goes through them.
import { computed, onUnmounted, ref, watch } from 'vue'
import { type Turn, frameMs, turnAt, turnMs, turnTo } from '@/lib/heading'
import type { MapView } from '@/types'
import OverlayHandle from './OverlayHandle.vue'
import { useOverlay } from './useOverlay'

/** The drawing's half size (px): the circle reaches its edge. */
const HALF = 100
/** The camera's view, shown as a wedge in front of us: half its width (radians) and its length (px). */
const WEDGE = { half: Math.PI / 6, len: 34 }
/** The alignment ring's radius (px): just inside the drawing's edge. */
const RING = HALF - 4

const view = ref<MapView | null>(null)
const { cfg, fps, pinned, pin } = useOverlay({
  pick: (o) => o.minimap,
  event: 'minimap',
  on: (v: MapView) => (view.value = v),
  take: (j) => (view.value = JSON.parse(j) as MapView),
})

/** Metres the circle reaches (the settings'; nothing is drawn before they are read). */
const radius = computed(() => cfg.value?.radius ?? 0)
/** Pixels per metre. */
const k = computed(() => (radius.value ? RING / radius.value : 0))

/** Where a point of the map is in the drawing (north up), from us; null when we are not placed yet. */
function at(x: number, y: number): { x: number; y: number; d: number } | null {
  const me = view.value?.me
  if (!me) return null
  const dx = x - me.x
  const dy = y - me.y
  return { x: dx * k.value, y: -dy * k.value, d: Math.hypot(dx, dy) }
}

/** A point of the map in the drawing; one beyond the circle sits on its edge, the way it is from us (`far`). */
function placed(x: number, y: number): { x: number; y: number; far: boolean } | null {
  const p = at(x, y)
  if (!p) return null
  const far = p.d > radius.value
  const f = far ? radius.value / p.d : 1
  return { x: p.x * f, y: p.y * f, far }
}

/** Party members: one beyond the circle on its edge, hollow. */
const mates = computed(() => {
  if (!cfg.value?.party) return []
  return (view.value?.party ?? []).flatMap((m) => {
    const p = placed(m.at.x, m.at.y)
    return p ? [{ name: m.name, ...p }] : []
  })
})

/** Props of the kinds the settings ask for: one beyond the circle on its edge, the way it is. */
const props = computed(() =>
  (view.value?.props ?? []).flatMap((o) => {
    if (o.kind === 'chest' ? !cfg.value?.chests : !cfg.value?.orbs) return []
    const p = placed(o.x, o.y)
    return p ? [{ kind: o.kind, ...p }] : []
  }),
)

/** The wedge of the way we face, drawn facing north and turned by `turn` (none while the game has not told it). */
const wedge = (() => {
  const pt = (a: number) => `${(Math.sin(a) * WEDGE.len).toFixed(1)},${(-Math.cos(a) * WEDGE.len).toFixed(1)}`
  return `M0,0 L${pt(-WEDGE.half)} A${WEDGE.len},${WEDGE.len} 0 0 1 ${pt(WEDGE.half)} Z`
})()

/**
 * The way we face as the wedge turns to it (radians, clockwise from north): the short way round from the last one
 * (`turnTo`), over the time since the last one came (`turnMs`), so it moves steadily at the rate the game tells it.
 * Drawn frame by frame at the panels' rate (`turnAt`), not by a transition at the screen's rate: the whole window over
 * the game is drawn again each time (Miau 2026-12-10). Before the settings are read it jumps.
 */
const angle = ref<number | null>(null)
let turn: Turn | null = null
let headingAt: number | null = null
let timer: ReturnType<typeof setTimeout> | undefined
function draw() {
  timer = undefined
  if (!turn) return
  const frame = fps.value ? frameMs(fps.value) : 0
  angle.value = frame ? turnAt(turn, performance.now(), frame) : turn.to
  if (angle.value !== turn.to) timer = setTimeout(draw, frame)
}
watch(
  () => view.value?.me?.heading ?? null,
  (h) => {
    clearTimeout(timer)
    if (h == null) {
      turn = null
      angle.value = null
      headingAt = null
      return
    }
    const now = performance.now()
    const to = turnTo(turn?.to ?? null, h)
    turn = { from: angle.value ?? to, to, at: now, ms: turnMs(headingAt, now) }
    headingAt = now
    draw()
  },
  { immediate: true },
)
onUnmounted(() => clearTimeout(timer))
</script>

<template>
  <div data-minimap w-50 flex flex-col>
    <svg w-50 h-50 :viewBox="`${-HALF} ${-HALF} ${HALF * 2} ${HALF * 2}`" aria-hidden="true">
      <!-- To line it up with the game's minimap. -->
      <circle
        v-if="!pinned"
        data-minimap-ring
        :r="RING"
        fill="none"
        stroke-dasharray="4 4"
        class="stroke-white/50"
        stroke-width="1.5"
      />
      <template v-if="view?.me">
        <path
          v-if="angle != null"
          data-minimap-wedge
          :d="wedge"
          class="fill-self/40 stroke-self"
          stroke-width="1"
          :style="{ transform: `rotate(${angle}rad)` }"
        />
        <circle r="4" class="fill-self stroke-black" stroke-width="1" />
        <!-- A chest: its lid, its body and the lock. -->
        <g
          v-for="(p, i) in props.filter((x) => x.kind === 'chest')"
          :key="`c${i}`"
          data-minimap-chest
          :data-far="p.far || undefined"
          :transform="`translate(${p.x.toFixed(1)},${p.y.toFixed(1)})`"
          class="fill-chest stroke-black"
          stroke-width="1"
        >
          <path d="M-5,-1.5 V-3 Q-5,-5.5 -2.5,-5.5 H2.5 Q5,-5.5 5,-3 V-1.5 Z" />
          <rect x="-5" y="-1.5" width="10" height="6" />
          <rect x="-1" y="-2.5" width="2" height="3" class="fill-black" stroke="none" />
        </g>
        <!-- An orb: a blue ring. -->
        <circle
          v-for="(p, i) in props.filter((x) => x.kind === 'questOrb')"
          :key="`o${i}`"
          data-minimap-orb
          :data-far="p.far || undefined"
          :cx="p.x"
          :cy="p.y"
          r="4"
          class="fill-none stroke-orb"
          stroke-width="2.5"
        />
        <g v-for="(m, i) in mates" :key="`m${i}`" data-minimap-mate>
          <circle
            :cx="m.x"
            :cy="m.y"
            r="4.5"
            :class="m.far ? 'fill-none stroke-good' : 'fill-good stroke-black'"
            stroke-width="1.5"
          />
          <text
            v-if="m.name"
            :x="m.x"
            :y="m.y - 7"
            text-anchor="middle"
            style="font-size: 10px"
            class="fill-white stroke-black"
            stroke-width="2.5"
            paint-order="stroke"
          >
            {{ m.name }}
          </text>
        </g>
      </template>
    </svg>
    <!-- Below what it shows: pinning takes it away without moving what is shown (the panel keeps its top). -->
    <OverlayHandle v-if="!pinned" @pin="pin()" />
  </div>
</template>
