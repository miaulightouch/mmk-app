// Rings or lines, by the height there is: the way the daily page lays out its cards (views/ProgressPage.vue), for a
// page with one strip that can be rings or lines and an area that takes the rest. Rings are used while the area still
// keeps `rows` rows of the game's item cells (a row is 6.25 rem); where it would keep less, the strip is lines.
// The height is measured with the rings laid out, so what the strip really takes is counted, not guessed; and again
// when the page's size changes (the window, the zoom) or `trigger` does (what the strip holds).
import { type Ref, type WatchSource, nextTick, onBeforeUnmount, ref, watch } from 'vue'

export function useRingFit(
  /** The page that holds both; it scrolls (or not) by itself. */
  page: Ref<HTMLElement | null | undefined>,
  /** The area that takes what the strip leaves. */
  area: Ref<HTMLElement | null | undefined>,
  trigger?: WatchSource,
  rows = 4,
) {
  /** True: lines (the rings would leave too little). */
  const compact = ref(false)
  let fitting = false
  let again = false
  async function refit() {
    const box = page.value
    if (!box || !area.value) return
    if (fitting) {
      again = true
      return
    }
    fitting = true
    try {
      compact.value = false
      await nextTick()
      const a = area.value
      if (a) {
        // The area's top from the page's top (its scrolled-off part counted), what is under it to the page's end.
        const top = a.getBoundingClientRect().top - box.getBoundingClientRect().top + box.scrollTop
        const room = box.clientHeight - top - (parseFloat(getComputedStyle(box).paddingBottom) || 0)
        const row = parseFloat(getComputedStyle(document.documentElement).fontSize) * 6.25
        compact.value = room < rows * row
      }
    } finally {
      fitting = false
    }
    if (again) {
      again = false
      await refit()
    }
  }
  const ro = new ResizeObserver(() => requestAnimationFrame(() => void refit()))
  watch(
    page,
    (el, old) => {
      if (old) ro.unobserve(old)
      if (el) ro.observe(el)
    },
    { immediate: true, flush: 'post' },
  )
  if (trigger) watch(trigger, () => void nextTick(refit), { flush: 'post' })
  watch(area, () => void nextTick(refit), { flush: 'post' })
  onBeforeUnmount(() => ro.disconnect())
  return compact
}
