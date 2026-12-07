// Window widths, as UnoCSS names them (presetWind4's breakpoints; `short` is ours, in uno.config.ts):
//   narrow   < sm (640px)   a phone held upright; panels stack and the page scrolls   (max-sm:)
//   medium   sm – lg        the default window (800 × 600) is designed for this one  (sm:max-lg:)
//   wide     ≥ lg (1024px)                                                           (lg:)
//   short    landscape and ≤ 500px tall: a phone held sideways, laid out like narrow (short:)
// Panels that only need to fit their own width use container queries (@container, @max-md: …) instead.
import { breakpointsTailwind, useBreakpoints, useMediaQuery } from '@vueuse/core'

const breakpoints = useBreakpoints(breakpointsTailwind)

/** The window is narrow (max-sm). */
export const useNarrow = () => breakpoints.smaller('sm')
/** A phone held sideways (short:). */
export const useShort = () => useMediaQuery('(orientation: landscape) and (max-height: 500px)')
