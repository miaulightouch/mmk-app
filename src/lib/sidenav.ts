// The side menu of pages (components/SideNav.vue), opened and closed by the button before the logo (components/MenuLogo.vue).
//   wide (lg and up)  a column beside the page, in the mode this device remembers: icons and names, icons
//                     only, or hidden. The button switches between the first two (from hidden, to the first).
//   medium            icons only, or hidden as remembered; the button lays the names over the page until a
//                     page is picked or the pointer goes down outside it, so the page keeps its width.
//   narrow, short     a drawer over the page (a phone), closed until the button opens it.
// The button's side column is filled while the names show.
import { breakpointsTailwind, createSharedComposable, useBreakpoints } from '@vueuse/core'
import { computed, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useNarrow, useShort } from '@/lib/media'
import { usePersisted } from '@/lib/persisted'

export type NavMode = 'full' | 'icon' | 'hidden'
const MODES: NavMode[] = ['full', 'icon', 'hidden']

export const useSideNav = createSharedComposable(() => {
  const stored = usePersisted<NavMode>('mmk.nav', 'icon')
  if (!MODES.includes(stored.value)) stored.value = 'icon'
  const narrow = useNarrow()
  const short = useShort()
  const wide = useBreakpoints(breakpointsTailwind).greaterOrEqual('lg')

  /** A phone: the menu is a drawer. */
  const drawer = computed(() => narrow.value || short.value)
  /** The drawer, or the names over the page (medium), shown for now. */
  const open = ref(false)

  /** The column beside the page: what it takes of the row (the drawer takes none). */
  const mode = computed<NavMode>(() => {
    if (drawer.value) return 'hidden'
    if (wide.value) return stored.value
    return stored.value === 'hidden' ? 'hidden' : 'icon'
  })
  /** The names are on screen: in the column, laid over the page, or in the drawer. */
  const expanded = computed(() => (drawer.value || !wide.value ? open.value : stored.value === 'full'))

  function toggle() {
    if (drawer.value || !wide.value) open.value = !open.value
    else stored.value = stored.value === 'full' ? 'icon' : 'full'
  }
  function hide() {
    open.value = false
    stored.value = 'hidden'
  }

  // A page picked, or the window resized into another kind: what was open for now closes.
  const route = useRoute()
  watch([() => route.name, drawer, wide], () => (open.value = false))

  /** The mode this device remembers (the settings page changes it). */
  return { mode, expanded, drawer, wide, open, toggle, hide, saved: stored }
})
