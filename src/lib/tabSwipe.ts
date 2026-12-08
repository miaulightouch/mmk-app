// Swipe sideways anywhere on a tabbed page's content to go to the previous or next tab (phone layouts only).
// Only a clearly horizontal swipe counts, and it stands aside for anything that already uses one:
//   - charts (canvas, or an element marked data-no-swipe): they pan, zoom and select with their own gestures
//   - anything that scrolled sideways during the swipe (a wide table), sliders, text fields, two fingers
//   - a swipe that starts at the screen's edge (the browser's own back gesture)
// A list scrolled to its end does not hold the swipe back: only a scroll that moved it does.
import { computed, nextTick, toValue, watch, type MaybeRefOrGetter, type Ref } from 'vue'
import { unrefElement, useEventListener, type MaybeElementRef } from '@vueuse/core'

/** How far (px) the finger must travel sideways. */
export const SWIPE_MIN = 56
/** Sideways travel over up-and-down travel. */
export const SWIPE_RATIO = 1.8
/** Starts this close (px) to a side of the screen belong to the browser. */
const EDGE = 20
const SKIP = 'canvas, [data-no-swipe], input, textarea, select, [role="slider"]'

export function useTabSwipe<T extends string>(
  el: MaybeElementRef,
  tabs: MaybeRefOrGetter<readonly T[]>,
  current: Ref<T>,
  enabled: MaybeRefOrGetter<boolean>,
) {
  const target = computed(() => unrefElement(el) as HTMLElement | undefined)
  let start: { x: number; y: number; scrolls: [HTMLElement, number][] } | null = null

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

  useEventListener(
    target,
    'touchstart',
    (e: TouchEvent) => {
      const root = target.value
      start = null
      if (!root || !toValue(enabled) || e.touches.length !== 1) return
      const t0 = e.touches[0]!
      const hit = e.target instanceof Element ? e.target : null
      if (!hit || hit.closest(SKIP) || t0.clientX < EDGE || t0.clientX > innerWidth - EDGE) return
      start = { x: t0.clientX, y: t0.clientY, scrolls: scrollers(hit, root) }
    },
    { passive: true },
  )

  useEventListener(
    target,
    'touchmove',
    (e: TouchEvent) => {
      if (e.touches.length > 1) start = null
    },
    { passive: true },
  )

  useEventListener(target, 'touchcancel', () => (start = null), { passive: true })

  useEventListener(
    target,
    'touchend',
    (e: TouchEvent) => {
      const s = start
      start = null
      const t0 = e.changedTouches[0]
      if (!s || !t0 || e.touches.length) return
      const dx = t0.clientX - s.x
      const dy = t0.clientY - s.y
      if (Math.abs(dx) < SWIPE_MIN || Math.abs(dx) < Math.abs(dy) * SWIPE_RATIO) return
      if (s.scrolls.some(([n, left]) => n.scrollLeft !== left)) return
      const keys = toValue(tabs)
      const i = keys.indexOf(current.value)
      const next = keys[i + (dx < 0 ? 1 : -1)]
      if (i < 0 || next === undefined) return
      current.value = next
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
