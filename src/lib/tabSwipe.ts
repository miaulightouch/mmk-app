// Swipe sideways anywhere on a tabbed page's content to go to the previous or next tab (phone layouts only). The
// content (`pane`) follows the finger; let go far or fast enough and it slides out while the next tab slides in from
// the other side, otherwise it springs back. Before the first tab and after the last it gives only a little.
// Only a clearly horizontal drag counts, and it stands aside for anything that already uses one:
//   - charts (canvas, or an element marked data-no-swipe): they pan, zoom and select with their own gestures
//   - anything that scrolled sideways during the drag (a wide table), sliders, text fields, two fingers
//   - a drag that starts at the screen's edge (the browser's own back gesture)
// A list scrolled to its end does not hold the drag back: only a scroll that moved it does. The motion is a
// transform on the pane alone (no layout), and none with `prefers-reduced-motion`.
import { computed, nextTick, toValue, watch, type MaybeRefOrGetter, type Ref } from 'vue'
import { unrefElement, useEventListener, type MaybeElementRef } from '@vueuse/core'
import { report } from '@/lib/report'

/** How far (px) the finger must travel sideways for the drag to begin. */
export const DRAG_MIN = 12
/** Sideways travel over up-and-down travel. */
export const SWIPE_RATIO = 1.8
/** A drag of at least this share of the pane's width turns the page; so does a fast flick of at least FLICK px/ms. */
const TURN = 0.33
const FLICK = 0.45
/** A flick still needs this much travel (px). */
const FLICK_MIN = 32
/** What a drag against an end moves the pane, of what the finger moved. */
const DAMP = 0.3
/** Starts this close (px) to a side of the screen belong to the browser. */
const EDGE = 20
const SKIP = 'canvas, [data-no-swipe], input, textarea, select, [role="slider"]'
const OUT_MS = 150
const IN_MS = 240
const BACK_MS = 200

interface Drag {
  x: number
  y: number
  scrolls: [HTMLElement, number][]
  /** undecided until the finger has moved DRAG_MIN; then the pane follows it (true) or the touch is not ours. */
  on: boolean | null
  dx: number
  /** Where and when the finger was lately, for its speed on letting go. */
  trail: { x: number; t: number }[]
}

export function useTabSwipe<T extends string>(
  el: MaybeElementRef,
  tabs: MaybeRefOrGetter<readonly T[]>,
  current: Ref<T>,
  enabled: MaybeRefOrGetter<boolean>,
  /** The part that moves: the tab's content, not the tab row or what stays on screen beside it. */
  pane?: MaybeElementRef,
) {
  const target = computed(() => unrefElement(el) as HTMLElement | undefined)
  const paneEl = () => (pane ? (unrefElement(pane) as HTMLElement | undefined) : undefined)
  const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches
  let drag: Drag | null = null
  /** A slide is running: no new drag until it is done. */
  let busy = false

  const scrollers = (from: Element, root: HTMLElement) => {
    const list: [HTMLElement, number][] = []
    for (let n: Element | null = from; n; n = n.parentElement) {
      if (
        n instanceof HTMLElement &&
        n.scrollWidth > n.clientWidth + 1 &&
        /auto|scroll/.test(getComputedStyle(n).overflowX)
      ) {
        list.push([n, n.scrollLeft])
      }
      if (n === root) break
    }
    return list
  }

  const neighbour = (dx: number) => {
    const keys = toValue(tabs)
    const i = keys.indexOf(current.value)
    return i < 0 ? undefined : keys[i + (dx < 0 ? 1 : -1)]
  }

  const shift = (p: HTMLElement, x: number) => (p.style.transform = x ? `translate3d(${x}px,0,0)` : '')

  /** The pane from `from` to `to` px (a transform it holds after). */
  async function slide(p: HTMLElement, from: number, to: number, ms: number) {
    shift(p, to)
    if (calm() || from === to) return
    const a = p.animate([{ transform: `translate3d(${from}px,0,0)` }, { transform: `translate3d(${to}px,0,0)` }], {
      duration: ms,
      easing: 'cubic-bezier(.22,.8,.25,1)',
    })
    // Cancelled by the next swipe (AbortError): the next slide takes over. Anything else is said.
    await a.finished.catch((e) => {
      if (!(e instanceof DOMException && e.name === 'AbortError')) report('tabSwipe')(e)
    })
  }

  /** A parent that scrolls up and down would grow a sideways scroll bar while the pane is off to a side. */
  const clip = (p: HTMLElement, on: boolean) => {
    const parent = p.parentElement
    if (parent) parent.style.overflowX = on ? 'clip' : ''
    p.style.willChange = on ? 'transform' : ''
  }

  async function turn(p: HTMLElement, dx: number, next: T) {
    busy = true
    const w = p.clientWidth || innerWidth
    const dir = dx < 0 ? -1 : 1
    try {
      await slide(p, dx, dir * w, OUT_MS)
      current.value = next
      await nextTick()
      // The new tab waits on the other side, and comes in.
      shift(p, -dir * w)
      await slide(p, -dir * w, 0, IN_MS)
    } finally {
      shift(p, 0)
      clip(p, false)
      busy = false
    }
  }

  async function back(p: HTMLElement, dx: number) {
    busy = true
    try {
      await slide(p, dx, 0, BACK_MS)
    } finally {
      shift(p, 0)
      clip(p, false)
      busy = false
    }
  }

  useEventListener(
    target,
    'touchstart',
    (e: TouchEvent) => {
      const root = target.value
      drag = null
      if (!root || busy || !toValue(enabled) || e.touches.length !== 1) return
      const t0 = e.touches[0]!
      const hit = e.target instanceof Element ? e.target : null
      if (!hit || hit.closest(SKIP) || t0.clientX < EDGE || t0.clientX > innerWidth - EDGE) return
      drag = { x: t0.clientX, y: t0.clientY, scrolls: scrollers(hit, root), on: null, dx: 0, trail: [] }
    },
    { passive: true },
  )

  useEventListener(
    target,
    'touchmove',
    (e: TouchEvent) => {
      const d = drag
      if (!d) return
      const p = paneEl()
      if (e.touches.length > 1 || d.scrolls.some(([n, left]) => n.scrollLeft !== left)) {
        drag = null
        if (p && d.on) void back(p, d.dx)
        return
      }
      const t0 = e.touches[0]!
      const dx = t0.clientX - d.x
      const dy = t0.clientY - d.y
      if (d.on === null) {
        // Not decided until the finger has gone a little: sideways, and mostly so, is ours; up or down never is.
        if (Math.max(Math.abs(dx), Math.abs(dy)) < DRAG_MIN) return
        d.on = Math.abs(dx) >= DRAG_MIN && Math.abs(dx) >= Math.abs(dy) * SWIPE_RATIO
        if (!d.on) {
          drag = null
          return
        }
        if (p) clip(p, true)
      }
      d.dx = dx
      d.trail.push({ x: t0.clientX, t: e.timeStamp })
      while (d.trail.length > 2 && e.timeStamp - d.trail[0]!.t > 100) d.trail.shift()
      if (p && !calm()) shift(p, neighbour(dx) === undefined ? dx * DAMP : dx)
    },
    { passive: true },
  )

  useEventListener(
    target,
    'touchcancel',
    () => {
      const d = drag
      drag = null
      const p = paneEl()
      if (d?.on && p) void back(p, d.dx)
    },
    { passive: true },
  )

  useEventListener(
    target,
    'touchend',
    (e: TouchEvent) => {
      const d = drag
      drag = null
      if (!d || !d.on || e.touches.length) return
      const p = paneEl()
      const end = e.changedTouches[0]
      const dx = end ? end.clientX - d.x : d.dx
      const next = neighbour(dx)
      const first = d.trail[0]
      const last = d.trail.at(-1)
      const speed = first && last && last.t > first.t ? Math.abs(last.x - first.x) / (last.t - first.t) : 0
      const w = p?.clientWidth || innerWidth
      const far = Math.abs(dx) >= w * TURN || (speed >= FLICK && Math.abs(dx) >= FLICK_MIN)
      // A flick the other way from the drag does not count: the finger came back.
      const same = !first || !last || Math.sign(last.x - first.x) === Math.sign(dx) || last.x === first.x
      if (next !== undefined && far && same) {
        if (p) void turn(p, calm() ? 0 : dx, next)
        else current.value = next
      } else if (p) void back(p, calm() ? 0 : neighbour(dx) === undefined ? dx * DAMP : dx)
    },
    { passive: true },
  )

  // Whichever way the tab changed (a swipe, a tap): the new one starts at its top, and its tab shows in a tab strip
  // that scrolls sideways. A page left scrolled down would show the new tab from the middle, or from below its end.
  watch(current, () => {
    if (!toValue(enabled)) return
    void nextTick(() => {
      const root = target.value
      if (!root) return
      for (const n of [root, ...root.querySelectorAll<HTMLElement>('*')]) {
        if (n.scrollTop > 0 && /auto|scroll/.test(getComputedStyle(n).overflowY)) n.scrollTop = 0
      }
      const scope = root.closest('main') ?? root
      scope
        .querySelector('[role="tab"][aria-selected="true"], [role="tab"][data-state="active"]')
        ?.scrollIntoView({ inline: 'nearest', block: 'nearest' })
    })
  })
}
