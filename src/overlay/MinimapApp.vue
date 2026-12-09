<script setup lang="ts">
// The minimap's floating window (src-tauri/src/overlay.rs makes the window; this is its page): marks over the game's own
// minimap, which it is placed on. Drawn from where we are (the centre) and where our party and the chests and orbs in view
// are (src-tauri/src/map.rs): north up, a metre as far as the setting's radius says the circle reaches. Not pinned: a ring
// to line it up with the game's, a handle, a pin button. Pinned: only the marks, and the mouse goes through them.
import { computed, onMounted, onUnmounted, ref, useTemplateRef } from 'vue'
import Icon from '@/components/Icon.vue'
import { api, listen } from '@/lib/backend'
import { t } from '@/lib/i18n'
import type { MapView, MinimapConfig } from '@/types'

/** The drawing's half size (px): the circle reaches its edge. */
const HALF = 100
/** The camera's view, shown as a wedge in front of us: half its width (radians) and its length (px). */
const WEDGE = { half: Math.PI / 6, len: 34 }

const view = ref<MapView | null>(null)
const cfg = ref<MinimapConfig | null>(null)
const root = useTemplateRef('root')

const radius = computed(() => cfg.value?.radius ?? 28)
const pinned = computed(() => cfg.value?.frame.pinned ?? false)
/** Pixels per metre. */
const k = computed(() => (HALF - 4) / radius.value)

/** Where a point of the map is in the drawing (north up), from us; null when we are not placed yet. */
function at(x: number, y: number): { x: number; y: number; d: number } | null {
  const me = view.value?.me
  if (!me) return null
  const dx = x - me.x
  const dy = y - me.y
  return { x: dx * k.value, y: -dy * k.value, d: Math.hypot(dx, dy) }
}

/** Party members: one beyond the circle sits on its edge, hollow. */
const mates = computed(() => {
  if (!cfg.value?.party) return []
  return (view.value?.party ?? []).flatMap((m) => {
    const p = at(m.at.x, m.at.y)
    if (!p) return []
    const far = p.d > radius.value
    const f = far ? radius.value / p.d : 1
    return [{ name: m.name, x: p.x * f, y: p.y * f, far }]
  })
})

/** Props within the circle, of the kinds the settings ask for. */
const props = computed(() =>
  (view.value?.props ?? []).flatMap((o) => {
    if (o.kind === 'chest' ? !cfg.value?.chests : !cfg.value?.orbs) return []
    const p = at(o.x, o.y)
    return p && p.d <= radius.value ? [{ kind: o.kind, x: p.x, y: p.y }] : []
  }),
)

/** The wedge of the way we face (none while the game has not told it). */
const wedge = computed(() => {
  const h = view.value?.me?.heading
  if (h == null) return ''
  const pt = (a: number) => `${(Math.sin(a) * WEDGE.len).toFixed(1)},${(-Math.cos(a) * WEDGE.len).toFixed(1)}`
  return `M0,0 L${pt(h - WEDGE.half)} A${WEDGE.len},${WEDGE.len} 0 0 1 ${pt(h + WEDGE.half)} Z`
})

async function frame() {
  cfg.value = (await api.getConfig()).overlay.minimap
  fit()
}
function fit() {
  const el = root.value
  if (el) void api.overlayFit('minimap', el.offsetWidth, el.offsetHeight)
}
function pin(v: boolean) {
  if (cfg.value) cfg.value.frame.pinned = v
  void api.overlayPin('minimap', v)
}

const stops: Array<() => void> = []
let size: ResizeObserver | undefined
onMounted(async () => {
  stops.push(await listen<MapView>('minimap', (v) => (view.value = v)))
  stops.push(await listen('overlay', () => void frame()))
  await frame()
  // The latest, if it came while this page was loading.
  for (const j of await api.overlayTake('minimap')) {
    try {
      view.value = JSON.parse(j) as MapView
    } catch {
      // Not a view.
    }
  }
  size = new ResizeObserver(fit)
  if (root.value) size.observe(root.value)
})
onUnmounted(() => {
  stops.forEach((s) => s())
  size?.disconnect()
})
</script>

<template>
  <div ref="root" data-minimap w-50 flex flex-col>
    <div
      v-if="!pinned"
      data-tauri-drag-region
      data-overlay-handle
      flex
      items-center
      gap-2
      pl-2
      pr-1
      h-8
      rounded-lg
      bg-raised
      border
      border-line-strong
      cursor-move
      shadow-xl
    >
      <Icon name="grip" :size="14" text-muted pointer-events-none />
      <span flex-1 text-xs text-muted pointer-events-none>{{ t('common.dragMove') }}</span>
      <button type="button" class="btn" h-6 px-2 text-xs data-overlay-pin @click="pin(true)">
        <Icon name="pin" :size="12" />
        {{ t('common.pin') }}
      </button>
    </div>
    <svg w-50 h-50 :viewBox="`${-HALF} ${-HALF} ${HALF * 2} ${HALF * 2}`" aria-hidden="true">
      <!-- To line it up with the game's minimap. -->
      <circle
        v-if="!pinned"
        data-minimap-ring
        r="96"
        fill="none"
        stroke-dasharray="4 4"
        class="stroke-white/50"
        stroke-width="1.5"
      />
      <template v-if="view?.me">
        <path v-if="wedge" data-minimap-wedge :d="wedge" class="fill-self/40 stroke-self" stroke-width="1" />
        <circle r="4" class="fill-self stroke-black" stroke-width="1" />
        <rect
          v-for="(p, i) in props.filter((x) => x.kind === 'chest')"
          :key="`c${i}`"
          data-minimap-chest
          :x="p.x - 4"
          :y="p.y - 4"
          width="8"
          height="8"
          class="fill-warn stroke-black"
          stroke-width="1"
        />
        <circle
          v-for="(p, i) in props.filter((x) => x.kind === 'questOrb')"
          :key="`o${i}`"
          data-minimap-orb
          :cx="p.x"
          :cy="p.y"
          r="4"
          class="fill-series-3 stroke-black"
          stroke-width="1"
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
  </div>
</template>
