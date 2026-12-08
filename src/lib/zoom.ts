// Page zoom, kept by this device (a viewer's own, never the host's): the root text size scales, and every size in the
// UI is in rem, so the layout, the icons and the canvas charts (whose fonts follow, lib/theme.ts) scale with it.
// The breakpoints follow it: they are taken on the window's width over the zoom (see `sync`), so a 1280 px window
// at 250% is laid out as the 512 px one it has become.
import { createSharedComposable, useEventListener } from '@vueuse/core'
import { computed, watch } from 'vue'
import { usePersisted } from '@/lib/persisted'
import { resetTheme } from '@/lib/theme'

export const ZOOM_STEPS = [50, 60, 75, 90, 100, 110, 125, 150, 175, 200, 225, 250]
const DEFAULT = 100

/** The step nearest `n`: a stored value from another version still lands on a step. */
const nearest = (n: number) => ZOOM_STEPS.reduce((a, b) => (Math.abs(b - n) < Math.abs(a - n) ? b : a))

/** Widths of Tailwind's breakpoints (rem × 16), which a layout at `percent` reaches at that many times the window's. */
export const BREAKPOINTS = { sm: 640, lg: 1024, xl: 1280 }
/** A phone held sideways: landscape, and at most this tall. */
export const SHORT = 500

let current = DEFAULT
/** The window's size as the page sees it: its own, over the zoom. */
export function effective(width: number, height: number, pct = current) {
  const z = pct / 100
  return { w: width / z, h: height / z, short: width > height && height / z <= SHORT }
}

/** What the CSS asks of the window's size (data-bp: the breakpoints reached; data-short): media queries would not follow the zoom. */
function sync() {
  const { w, short } = effective(innerWidth, innerHeight)
  const root = document.documentElement
  root.dataset.bp = Object.entries(BREAKPOINTS)
    .filter(([, px]) => w >= px)
    .map(([name]) => name)
    .join(' ')
  root.toggleAttribute('data-short', short)
}

function apply(pct: number) {
  current = pct
  document.documentElement.style.fontSize = pct === DEFAULT ? '' : `${pct}%`
  resetTheme()
  sync()
}

/** Set before the first paint, so the page does not jump when the app mounts. */
export function applyStoredZoom() {
  const raw = Number(JSON.parse(localStorage.getItem('mmk.zoom') ?? 'null'))
  apply(Number.isFinite(raw) && raw > 0 ? nearest(raw) : DEFAULT)
  addEventListener('resize', sync)
}

export const useZoom = createSharedComposable(() => {
  const stored = usePersisted<number>('mmk.zoom', DEFAULT)
  const percent = computed({
    get: () => nearest(stored.value),
    set: (v: number) => (stored.value = nearest(v)),
  })
  watch(percent, apply, { immediate: true })
  const index = () => ZOOM_STEPS.indexOf(percent.value)
  const canIn = computed(() => index() < ZOOM_STEPS.length - 1)
  const canOut = computed(() => index() > 0)
  const zoomIn = () => canIn.value && (percent.value = ZOOM_STEPS[index() + 1]!)
  const zoomOut = () => canOut.value && (percent.value = ZOOM_STEPS[index() - 1]!)
  const reset = () => (percent.value = DEFAULT)

  // Ctrl and + − 0 (⌘ on a Mac), as in a browser; the window's own zoom would otherwise take them.
  useEventListener(window, 'keydown', (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return
    if (e.key === '+' || e.key === '=') zoomIn()
    else if (e.key === '-' || e.key === '_') zoomOut()
    else if (e.key === '0') reset()
    else return
    e.preventDefault()
  })
  return { percent, canIn, canOut, zoomIn, zoomOut, reset }
})
