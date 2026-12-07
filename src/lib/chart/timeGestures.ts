// Pointer input of every time chart (the meter's DPS chart and the analysis page's), the same with a mouse and a
// finger where it can be:
//   mouse   click: tap · drag sideways: select (or scroll, for charts without) · wheel: zoom (sideways: scroll) ·
//           double click: reset
//   touch   tap: tap · drag sideways: select (or scroll) · press and hold, then move: values under the finger ·
//           two fingers: zoom and scroll · double tap: reset · drag up or down: the page scrolls (touch-action pan-y)
import { useEventListener } from '@vueuse/core'
import { onBeforeUnmount, type ShallowRef } from 'vue'

export interface Point {
  x: number
  y: number
}

export interface TimeGestureHandlers {
  /** Zoom by `factor` (over 1: in) around `x` px from the element's left edge. */
  zoom(factor: number, x: number): void
  /** Content moved `dx` px to the right. */
  pan(dx: number): void
  reset(): void
  /** A click or tap. */
  tap?(p: Point, touch: boolean): void
  /** Mouse over the element, or a finger held on it; null when gone. */
  hover?(p: Point | null): void
  /** Dragging sideways picks a stretch (from x0 to x1 px); without it, a drag scrolls. `end` with null: cancelled. */
  select?: { move(x0: number, x1: number): void; end(x0: number, x1: number): void; cancel(): void }
}

const HOLD_MS = 400
/** How far a finger may drift before it is a drag; a mouse, less. */
const SLOP = 8
const MOUSE_SLOP = 4
const DOUBLE_MS = 300
const WHEEL_IN = 1.25

export function useTimeGestures(el: Readonly<ShallowRef<HTMLElement | null>>, h: TimeGestureHandlers) {
  const touches = new Map<number, Point>()
  let mode: 'none' | 'pending' | 'drag' | 'hold' | 'pinch' = 'none'
  let touch = false
  let hold = 0
  let start: Point = { x: 0, y: 0 }
  let last: Point = { x: 0, y: 0 }
  let pinchAt = { d: 0, x: 0 }
  let lastTap = { at: 0, x: 0, y: 0 }

  const local = (e: { clientX: number; clientY: number }): Point => {
    const r = el.value!.getBoundingClientRect()
    return { x: e.clientX - r.left, y: e.clientY - r.top }
  }
  const clearHold = () => {
    clearTimeout(hold)
    hold = 0
  }
  const pinch = () => {
    const [a, b] = [...touches.values()]
    return { d: Math.hypot(a!.x - b!.x, a!.y - b!.y), x: (a!.x + b!.x) / 2 }
  }
  /** Stop what one finger (or the mouse) was doing. */
  function drop() {
    clearHold()
    if (mode === 'drag') h.select?.cancel()
    if (mode === 'hold') h.hover?.(null)
  }

  function down(e: PointerEvent) {
    if (e.pointerType === 'mouse' && e.button !== 0) return
    const p = local(e)
    touch = e.pointerType !== 'mouse'
    // (Throws for a pointer the browser does not know, as a made-up one in a test.)
    try {
      el.value!.setPointerCapture(e.pointerId)
    } catch {
      /* moves still come while over the element */
    }
    if (touch) {
      touches.set(e.pointerId, p)
      if (touches.size === 2) {
        drop()
        mode = 'pinch'
        pinchAt = pinch()
        return
      }
      if (touches.size > 2) return
      hold = window.setTimeout(() => {
        hold = 0
        if (mode !== 'pending') return
        mode = 'hold'
        h.hover?.(last)
      }, HOLD_MS)
    } else e.preventDefault()
    mode = 'pending'
    start = last = p
  }

  function move(e: PointerEvent) {
    const p = local(e)
    if (e.pointerType === 'mouse' && mode === 'none') return h.hover?.(p)
    if (e.pointerType !== 'mouse') {
      if (!touches.has(e.pointerId)) return
      touches.set(e.pointerId, p)
    }
    if (mode === 'pinch') {
      if (touches.size < 2) return
      const now = pinch()
      if (pinchAt.d > 0 && now.d > 0) h.zoom(now.d / pinchAt.d, now.x)
      h.pan(now.x - pinchAt.x)
      pinchAt = now
    } else if (mode === 'pending') {
      const dx = p.x - start.x,
        dy = p.y - start.y
      if (Math.hypot(dx, dy) <= (touch ? SLOP : MOUSE_SLOP)) return
      clearHold()
      // Up or down with a finger: the page's (it scrolls, and the pointer is cancelled).
      if (touch && Math.abs(dy) > Math.abs(dx)) {
        mode = 'none'
        return
      }
      mode = 'drag'
      if (h.select) h.select.move(start.x, p.x)
      else h.pan(p.x - last.x)
      last = p
    } else if (mode === 'drag') {
      if (h.select) h.select.move(start.x, p.x)
      else h.pan(p.x - last.x)
      last = p
    } else if (mode === 'hold') {
      last = p
      h.hover?.(p)
    }
  }

  function up(e: PointerEvent) {
    const cancelled = e.type === 'pointercancel'
    const p = local(e)
    if (e.pointerType !== 'mouse') {
      if (!touches.delete(e.pointerId)) return
      // A finger left a pinch: the other does nothing until it is lifted too.
      if (mode === 'pinch') {
        if (!touches.size) mode = 'none'
        return
      }
    }
    clearHold()
    const was = mode
    mode = 'none'
    if (was === 'drag') {
      if (!h.select) return
      if (cancelled) h.select.cancel()
      else h.select.end(start.x, p.x)
    } else if (was === 'hold') h.hover?.(null)
    else if (was === 'pending' && !cancelled) {
      const now = performance.now()
      if (touch && now - lastTap.at < DOUBLE_MS && Math.hypot(p.x - lastTap.x, p.y - lastTap.y) < 24) {
        lastTap.at = 0
        h.reset()
        return
      }
      lastTap = { at: now, x: p.x, y: p.y }
      h.tap?.(p, touch)
    }
    if (e.pointerType === 'mouse' && !cancelled) h.hover?.(p)
  }

  function leave(e: PointerEvent) {
    if (e.pointerType === 'mouse' && mode === 'none') h.hover?.(null)
  }

  function wheel(e: WheelEvent) {
    e.preventDefault()
    if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) h.pan(-e.deltaX)
    else if (e.shiftKey) h.pan(-e.deltaY)
    // A trackpad's pinch comes as a wheel with ctrl, in small steps.
    else h.zoom(e.ctrlKey ? Math.exp(-e.deltaY / 100) : e.deltaY < 0 ? WHEEL_IN : 1 / WHEEL_IN, local(e).x)
  }

  // A held finger is ours, not the browser's menu.
  const menu = (e: Event) => {
    if (mode !== 'none') e.preventDefault()
  }

  useEventListener(el, 'pointerdown', down)
  useEventListener(el, 'pointermove', move)
  useEventListener(el, ['pointerup', 'pointercancel'], up)
  useEventListener(el, 'pointerleave', leave)
  useEventListener(el, 'wheel', wheel, { passive: false })
  useEventListener(el, 'dblclick', () => h.reset())
  useEventListener(el, 'contextmenu', menu)
  onBeforeUnmount(clearHold)
  /** Whether a press is under way (values then follow it only). */
  return { busy: () => mode !== 'none' }
}
