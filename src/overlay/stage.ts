// The panels' page over the game (StageApp.vue; its window: src-tauri/src/overlay.rs): what the page and its panels
// share, and how a panel's place and size follow from its settings and the size of the game's drawing area.
import type { ComputedRef, InjectionKey, Ref } from 'vue'
import type { OverlayWidget } from '@/lib/backend'
import type { OverlayConfig, OverlayFrame } from '@/types'

/** What the page gives its panels. */
export type Stage = {
  /** The panels' settings (null until read). */
  config: Ref<OverlayConfig | null>
  /** The settings were read once. */
  loaded: Promise<void>
}

/** What a panel gives what it shows (useOverlay, OverlayHandle). */
export type Panel = {
  widget: OverlayWidget
  pinned: ComputedRef<boolean>
  /** Pin it where it is. */
  pin: () => void
  /** Start dragging it (from its handle). */
  drag: (e: PointerEvent) => void
}

export const STAGE: InjectionKey<Stage> = Symbol('stage')
export const PANEL: InjectionKey<Panel> = Symbol('panel')

/** Where a panel goes before it is placed: a corner or edge of the drawing area. */
export type Corner = 'topRight' | 'right' | 'left' | 'bottomLeft'

/** Every panel: whether it shows the game's view (so it goes while the game is not in front), and where it starts. */
export const PANELS: ReadonlyArray<{ widget: OverlayWidget; needsGame: boolean; corner: Corner }> = [
  { widget: 'notice', needsGame: false, corner: 'topRight' },
  { widget: 'minimap', needsGame: true, corner: 'right' },
  { widget: 'meter', needsGame: true, corner: 'left' },
  { widget: 'altering', needsGame: true, corner: 'bottomLeft' },
]

/** How far a panel that is not placed yet starts from the edge (css pixels). */
const MARGIN = 16

export function frameOf(c: OverlayConfig, w: OverlayWidget): OverlayFrame {
  return w === 'notice' ? c.notice : c[w].frame
}

/** The settings ask for the panel (the notices' is always on: it shows as notices come). */
export function isOn(c: OverlayConfig, w: OverlayWidget): boolean {
  return w === 'notice' || c[w].on
}

/** A panel's zoom: its scale, grown or shrunk with the drawing area's height against what it was when placed. */
export function zoomOf(f: OverlayFrame, heightPx: number): number {
  const own = f.scale / 100
  const z = f.refH && heightPx > 0 ? (own * heightPx) / f.refH : own
  return Math.min(4, Math.max(0.3, z))
}

type Size = { w: number; h: number }

/** Where a panel that is not placed yet goes, its top left corner (css pixels): `size` is the panel's, as drawn. */
export function cornerAt(corner: Corner, stage: Size, size: Size): { x: number; y: number } {
  switch (corner) {
    case 'topRight':
      return { x: stage.w - size.w - MARGIN, y: MARGIN }
    case 'right':
      return { x: stage.w - size.w - MARGIN, y: stage.h / 6 }
    case 'left':
      return { x: MARGIN, y: (stage.h - size.h) / 2 }
    case 'bottomLeft':
      return { x: MARGIN, y: stage.h - size.h - MARGIN }
  }
}

/** A panel's top left corner kept inside the drawing area (as much of it as fits). */
export function inside(p: { x: number; y: number }, stage: Size, size: Size): { x: number; y: number } {
  return {
    x: Math.max(0, Math.min(p.x, stage.w - size.w)),
    y: Math.max(0, Math.min(p.y, stage.h - size.h)),
  }
}

/** What the app last told of the game: it is in front, a fight is going on. */
export type Now = { front: boolean; combat: boolean }

/**
 * A panel the settings ask for is shown now: one being placed always (so it can be); a pinned one that shows the game's
 * view only while the game is in front, and the ranking set to show only in a fight only while one is going on.
 */
export function showsNow(c: OverlayConfig, p: (typeof PANELS)[number], now: Now): boolean {
  if (!isOn(c, p.widget)) return false
  if (!frameOf(c, p.widget).pinned) return true
  if (p.needsGame && !now.front) return false
  return !(p.widget === 'meter' && c.meter.combatOnly && !now.combat)
}
