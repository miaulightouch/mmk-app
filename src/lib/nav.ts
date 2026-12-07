// Small pieces shared by pages: going back, the Esc key, and images that fail to load.
import { onKeyStroke } from '@vueuse/core'
import { useRouter } from 'vue-router'

/** Back to where we came from, or to the meter when opened straight from a link. */
export function useBack() {
  const router = useRouter()
  return () => (window.history.state?.back ? router.back() : router.push({ name: 'meter' }))
}

/** Call `cb` on Esc while the component lives; not while a menu, list or dialog is open (Esc closes that).
 * Open ones are found by the attribute Reka UI (as of 2.12, DismissableLayer) puts on each open layer:
 * not part of its documented API, so check it when upgrading Reka UI (Esc on an open list must not go back). */
export function useEscape(cb: () => void) {
  onKeyStroke('Escape', (e) => {
    if (e.defaultPrevented || document.querySelector('[data-dismissable-layer]')) return
    cb()
  })
}

/** An icon missing from the cache leaves a blank space, not a broken image. */
export const hideBroken = (e: Event) => ((e.target as HTMLElement).style.visibility = 'hidden')
