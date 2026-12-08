// Window widths, as UnoCSS names them (presetWind4's breakpoints; `short` is ours, in uno.config.ts):
//   narrow   < sm (640px)   a phone held upright; panels stack and the page scrolls   (max-sm:)
//   medium   sm – lg        the default window (800 × 600) is designed for this one  (sm:max-lg:)
//   wide     ≥ lg (1024px)                                                           (lg:)
//   short    landscape and ≤ 500px tall: a phone held sideways, laid out like narrow (short:)
// Panels that only need to fit their own width use container queries (@container, @max-md: …) instead.
import { useWindowSize } from '@vueuse/core'
import { computed } from 'vue'
import { BREAKPOINTS, effective, useZoom } from '@/lib/zoom'

// Sizes are the window's over the page zoom (lib/zoom.ts): the same as the CSS variants see (uno.config.ts).
const size = () => {
  const { width, height } = useWindowSize()
  const zoom = useZoom().percent
  return computed(() => effective(width.value, height.value, zoom.value))
}

/** The window is narrow (max-sm). */
export const useNarrow = () => {
  const s = size()
  return computed(() => s.value.w < BREAKPOINTS.sm)
}
/** At least lg. */
export const useWide = () => {
  const s = size()
  return computed(() => s.value.w >= BREAKPOINTS.lg)
}
/** A phone held sideways (short:). */
export const useShort = () => {
  const s = size()
  return computed(() => s.value.short)
}
