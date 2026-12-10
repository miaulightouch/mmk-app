// What the panels over the game share (StageApp.vue holds them, src-tauri/src/overlay.rs makes their window): the
// panel's settings and whether it is pinned, pinning it, and the latest of what came while its part of the page was
// loading. Each panel says only what it shows.
import { type ComputedRef, computed, inject, onMounted, onUnmounted } from 'vue'
import { api, listen } from '@/lib/backend'
import { report } from '@/lib/report'
import type { OverlayConfig, OverlayFrame } from '@/types'
import { PANEL, STAGE } from './stage'

type Options<C extends { frame: OverlayFrame }, E> = {
  /** This panel's part of the settings. */
  pick: (o: OverlayConfig) => C
  /** The event that brings what the panel shows, and what to do with it. */
  event: string
  on: (payload: E) => void
  /** One of what came before the panel was listening (JSON, as the app kept it). */
  take: (json: string) => void
}

export function useOverlay<C extends { frame: OverlayFrame }, E>(o: Options<C, E>) {
  const stage = inject(STAGE)!
  const panel = inject(PANEL)!
  const cfg: ComputedRef<C | null> = computed(() => (stage.config.value ? o.pick(stage.config.value) : null))

  const stops: Array<() => void> = []
  onMounted(async () => {
    stops.push(await listen<E>(o.event, o.on))
    await stage.loaded
    // What came while this panel was loading.
    for (const j of await api.overlayTake(panel.widget)) {
      try {
        o.take(j)
      } catch (e) {
        report(`overlay ${panel.widget}: what came before the panel listened`)(e)
      }
    }
  })
  onUnmounted(() => stops.forEach((s) => s()))

  /** The panels' rate (none before the settings are read). */
  const fps = computed(() => stage.config.value?.fps ?? null)

  return { cfg, fps, pinned: panel.pinned, pin: panel.pin, loaded: stage.loaded }
}
