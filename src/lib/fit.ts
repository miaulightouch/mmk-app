// v-fit: keep a line of text on one line, shrinking its font (down to 8 px) until it fits its box.
import type { Directive } from 'vue'

const MIN_PX = 8
const observers = new WeakMap<HTMLElement, ResizeObserver>()

function fit(el: HTMLElement) {
  el.style.fontSize = ''
  let px = parseFloat(getComputedStyle(el).fontSize)
  while (el.scrollWidth > el.clientWidth && px > MIN_PX) {
    px -= 0.5
    el.style.fontSize = `${px}px`
  }
}

export const vFit: Directive<HTMLElement> = {
  mounted(el) {
    const ro = new ResizeObserver(() => fit(el))
    ro.observe(el)
    observers.set(el, ro)
    fit(el)
  },
  updated(el) {
    fit(el)
  },
  unmounted(el) {
    observers.get(el)?.disconnect()
    observers.delete(el)
  },
}
