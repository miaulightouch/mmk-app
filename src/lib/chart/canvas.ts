// What every canvas chart does the same way: a backing store at the screen's pixel density, at most one
// draw per animation frame, and a redraw when the canvas changes size.
import { useResizeObserver } from '@vueuse/core'
import { onBeforeUnmount, onMounted, type ShallowRef } from 'vue'

export interface Frame {
  /** CSS px. */
  w: number
  h: number
  dpr: number
  /** Size the backing store, clear it and return the context, scaled to CSS px. */
  begin(): CanvasRenderingContext2D
}

/** Call `draw` on the next animation frame after each `schedule()`, when the canvas has a size. `draw`
 * may return before `frame.begin()` to keep what is drawn. */
export function useCanvas(
  canvas: Readonly<ShallowRef<HTMLCanvasElement | null>>,
  draw: (frame: Frame) => void,
  onResize?: () => void,
) {
  let raf = 0
  function run() {
    raf = 0
    const el = canvas.value
    if (!el) return
    const dpr = window.devicePixelRatio || 1
    const w = el.clientWidth,
      h = el.clientHeight
    if (!w || !h) return
    draw({
      w,
      h,
      dpr,
      begin() {
        if (el.width !== Math.round(w * dpr) || el.height !== Math.round(h * dpr)) {
          el.width = Math.round(w * dpr)
          el.height = Math.round(h * dpr)
        }
        const ctx = el.getContext('2d')!
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
        ctx.clearRect(0, 0, w, h)
        return ctx
      },
    })
  }
  const schedule = () => {
    if (!raf) raf = requestAnimationFrame(run)
  }
  useResizeObserver(canvas, () => {
    onResize?.()
    schedule()
  })
  onMounted(schedule)
  onBeforeUnmount(() => cancelAnimationFrame(raf))
  return { schedule }
}
