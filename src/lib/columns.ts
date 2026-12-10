// Number columns as wide as their widest text (head or value) as drawn: the meter's ranking and the fight analysis's
// list size theirs alike. Measured on every update, before it is painted (the text grows in a live fight: 9.9萬 to
// 10.1萬 must not be drawn once in the old width), and again when the table is resized or the web font comes; the
// text's width in a font differs between browsers. Until measured, estimated (fit).
import { useResizeObserver } from '@vueuse/core'
import { computed, onBeforeUnmount, shallowRef, watch, type Ref, type WatchSource } from 'vue'

/** The cell's padding, both sides. It is part of the width, as some browsers (Safari) take a table cell's width with
 * its padding whatever its box-sizing. */
export const PAD = '0.5rem'

/** Estimated width of the widest of these with the padding: digits and signs are one ch in the monospace cells, a CJK
 * character (萬, 億, the heads) one em; each length of text is a term of a CSS max(). */
export function fit(xs: string[]) {
  const terms = new Set<string>()
  for (const x of xs) {
    let c = 0,
      e = 0
    for (const k of x) {
      if (k.codePointAt(0)! >= 0x2e80) e++
      else c++
    }
    terms.add(e ? `${c}ch + ${e}em` : `${c}ch`)
  }
  return { width: `calc(max(${[...terms].map((t) => `(${t})`).join(', ')}) + ${PAD})` }
}

/**
 * Widths of the columns whose cells (head and body) carry `data-col="<name>"` in `table`. `texts` gives each column's
 * head and values, for the estimate; `source` is what changes them.
 */
export function useColumnWidths<C extends string>(table: Ref<HTMLElement | null>, source: WatchSource, texts: () => Record<C, string[]>) {
  /** Widest text of each column, px, rounded up (and one more is given: some browsers lay out tables in whole px). */
  const measured = shallowRef<Partial<Record<C, number>>>({})
  function measure() {
    const t = table.value
    if (!t) return
    const range = document.createRange()
    const next: Partial<Record<C, number>> = {}
    for (const el of t.querySelectorAll<HTMLElement>('[data-col]')) {
      if (!el.offsetParent) continue
      range.selectNodeContents(el)
      const c = el.dataset.col as C
      next[c] = Math.max(next[c] ?? 0, Math.ceil(range.getBoundingClientRect().width))
    }
    const old = measured.value
    const keys = new Set([...Object.keys(next), ...Object.keys(old)]) as Set<C>
    if ([...keys].some((c) => next[c] !== old[c])) measured.value = next
  }
  // Right after the update reaches the page, before it is painted; a change of width is laid out in the same tick.
  watch(source, measure, { flush: 'post', immediate: true })
  // A resize or the font: a frame later, out of the observer's callback.
  let frame = 0
  const later = () => (frame ||= requestAnimationFrame(() => ((frame = 0), measure())))
  useResizeObserver(table, later)
  void document.fonts?.ready.then(later)
  onBeforeUnmount(() => cancelAnimationFrame(frame))

  const widths = computed(() => {
    const t = texts()
    const out = {} as Record<C, { width: string }>
    for (const c of Object.keys(t) as C[]) {
      const w = measured.value[c]
      out[c] = w ? { width: `calc(${w + 1}px + ${PAD})` } : fit(t[c])
    }
    return out
  })
  return { widths, measure }
}
