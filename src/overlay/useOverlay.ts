// What the floating windows' pages share (src-tauri/src/overlay.rs makes the windows): the settings of the window and
// whether it is pinned, telling the window how much room the page needs, pinning, and the latest of what came while the
// page was loading. Each page says only what its window shows.
import { type Ref, type ShallowRef, computed, onMounted, onUnmounted, ref } from 'vue'
import { type OverlayWidget, api, listen } from '@/lib/backend'
import { report } from '@/lib/report'
import type { OverlayConfig, OverlayFrame } from '@/types'

type Options<C extends { frame: OverlayFrame }, E> = {
  widget: OverlayWidget
  /** The page's root element: the window is sized to it. */
  root: Readonly<ShallowRef<HTMLElement | null>>
  /** This window's part of the settings. */
  pick: (o: OverlayConfig) => C
  /** The event that brings what the window shows, and what to do with it. */
  event: string
  on: (payload: E) => void
  /** One of what came before the page was listening (JSON, as the window kept it). */
  take: (json: string) => void
  /** The settings were read again. */
  onFrame?: () => void
}

export function useOverlay<C extends { frame: OverlayFrame }, E>(o: Options<C, E>) {
  const cfg = ref(null) as Ref<C | null>
  /** The settings are read (what comes before is shown by them as they are read). */
  let done = () => {}
  const loaded = new Promise<void>((r) => (done = r))
  const pinned = computed(() => cfg.value?.frame.pinned ?? false)

  async function frame() {
    cfg.value = o.pick((await api.getConfig()).overlay)
    o.onFrame?.()
    fit()
  }
  function fit() {
    const el = o.root.value
    if (el) void api.overlayFit(o.widget, el.offsetWidth, el.offsetHeight)
  }
  function pin(v: boolean) {
    if (cfg.value) cfg.value.frame.pinned = v
    void api.overlayPin(o.widget, v)
  }

  const stops: Array<() => void> = []
  let size: ResizeObserver | undefined
  onMounted(async () => {
    stops.push(await listen<E>(o.event, o.on))
    stops.push(await listen('overlay', () => void frame()))
    await frame()
    done()
    // What came while this page was loading.
    for (const j of await api.overlayTake(o.widget)) {
      try {
        o.take(j)
      } catch (e) {
        report(`overlay ${o.widget}: what came before the page listened`)(e)
      }
    }
    size = new ResizeObserver(fit)
    if (o.root.value) size.observe(o.root.value)
  })
  onUnmounted(() => {
    stops.forEach((s) => s())
    size?.disconnect()
  })

  return { cfg, pinned, pin, loaded }
}
