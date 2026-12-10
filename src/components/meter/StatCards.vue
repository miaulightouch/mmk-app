<script setup lang="ts">
// A row of number cards, the meter's page's and the fight analysis's alike: all in one row wherever every label
// and value fits whole, else in two rows (as many on each as it takes). The label over the value (beside it when the cards are wide enough, or the window is short), type growing with the
// row. A number is shown in full where its card has room for it, shortened where not (FitNumber); the row is laid
// out for the short ones, so the room a card gets never depends on it. A card may have a line under its value,
// shown where the row is wide enough. A tap on a card shows its number in full whatever the room (and back), or,
// when it has more to say, all of it in a popover (touch screens have no hover).
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui'
import { useResizeObserver } from '@vueuse/core'
import { nextTick, onBeforeUnmount, ref, useTemplateRef, watch } from 'vue'
import FitNumber from '@/components/ui/FitNumber.vue'
import StatSpark from './StatSpark.vue'

const props = defineProps<{ cards: StatCard[] }>()

/** Cards showing their number in full. */
const exact = ref(new Set<string>())
function flip(c: StatCard) {
  if (!c.full) return
  const s = new Set(exact.value)
  if (!s.delete(c.label)) s.add(c.label)
  exact.value = s
}
const more = (c: StatCard) => !!(c.sub || c.note)
// One row when every card's label and value fit whole: their widths, with the cards' padding and the gaps, against
// the row's (the type grows with the row, so it is the same in one row and in two). Where the label would sit beside
// the value (a wide row, a short window) but that does not fit, over it first; two rows only when that does not
// fit either. Measured anew from the cards as they lay out by themselves whenever the row or the numbers change.
const row = useTemplateRef('row')
const one = ref(true)
/** The label over the value where beside it they would not fit in one row. */
const stack = ref(false)
let frame = 0
/** The text's own width as drawn (a Range, as lib/columns.ts: an element's scroll width differs between browsers for
 * text cut short with …). */
const range = document.createRange()
function textWidth(x: HTMLElement) {
  range.selectNodeContents(x)
  return range.getBoundingClientRect().width
}
/** The width a label or value needs: a FitNumber's short text (or its full one where a tap asks for it whole). */
function need(x: HTMLElement) {
  const n = x.querySelector<HTMLElement>('[data-fitnum]')
  if (!n) return textWidth(x)
  return n.querySelector<HTMLElement>(n.hasAttribute('data-whole') ? '[data-full]' : '[data-short]')!.getBoundingClientRect().width
}
function measure() {
  frame = 0
  const el = row.value
  if (!el) return
  const cards = [...el.children] as HTMLElement[]
  const gaps = (parseFloat(getComputedStyle(el).columnGap) || 0) * (cards.length - 1)
  // The columns are equal: the widest card's need, as many times as there are cards.
  let beside = 0,
    over = 0,
    across = false
  for (const c of cards) {
    const box = c.querySelector<HTMLElement>('[data-fit]')
    if (!box) continue
    const cs = getComputedStyle(box)
    const card = getComputedStyle(c)
    const edge = parseFloat(card.borderLeftWidth) + parseFloat(card.borderRightWidth) + parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight)
    const parts = [...box.children].map((x) => need(x as HTMLElement))
    across ||= cs.flexDirection === 'row'
    beside = Math.max(beside, edge + parts.reduce((a, b) => a + b, 0) + (parseFloat(cs.columnGap) || 0))
    over = Math.max(over, edge + Math.max(0, ...parts))
  }
  beside = beside * cards.length + gaps
  over = over * cards.length + gaps
  const room = el.clientWidth + 0.5
  stack.value = across && beside > room && over <= room
  one.value = (across && beside <= room) || over <= room
  nextTick(check)
}
/** Whatever the sums said: one row that still cuts something short is two. */
function check() {
  const el = row.value
  if (el && one.value && [...el.querySelectorAll<HTMLElement>('[data-fit] > span')].some((x) => need(x) > x.getBoundingClientRect().width + 0.5)) {
    one.value = false
    stack.value = false
  }
}
/** Back to the cards' own layout, then measure it. */
function schedule() {
  frame ||= requestAnimationFrame(() => {
    // Out of the observer's callback: a change of layout inside it would hold back other observers' notes.
    stack.value = false
    one.value = true
    nextTick(measure)
  })
}
watch(() => props.cards.map((c) => c.label + c.text), schedule, { flush: 'post', immediate: true })
watch(exact, schedule, { flush: 'post' })
// The row's width, not its height (which two rows change).
let width = 0
useResizeObserver(row, ([e]) => {
  const w = e!.contentRect.width
  if (w === width) return
  width = w
  schedule()
})
onBeforeUnmount(() => cancelAnimationFrame(frame))
const cols = () => ({ gridTemplateColumns: `repeat(${one.value ? props.cards.length : Math.ceil(props.cards.length / 2)}, minmax(0, 1fr))` })
</script>

<script lang="ts">
export interface StatCard {
  label: string
  text: string
  /** The number in full, when `text` shortens it. */
  full?: string
  /** Under the value, where the row is wide enough (and in the popover). */
  sub?: string
  /** More, in the popover. */
  note?: string
  /** The value in the accent color, or in this one. */
  accent?: boolean
  color?: string
  bad?: boolean
  /** Line drawn behind the value. */
  spark?: 'dps' | 'crit'
}
</script>

<template>
  <section ref="row" grid gap-2 max-sm:gap-1 class="@container" :style="cols()" data-stat-cards>
    <PopoverRoot v-for="c in cards" :key="c.label">
      <PopoverTrigger as-child :disabled="!more(c)">
        <div
          class="card"
          relative overflow-hidden text-left
          :class="{ 'cursor-pointer': more(c) || !!c.full }"
          :role="more(c) ? 'button' : undefined"
          :tabindex="more(c) ? 0 : undefined"
          @click="more(c) || flip(c)"
        >
          <StatSpark v-if="c.spark" :kind="c.spark" />
          <div
            data-fit
            relative flex flex-col gap-0.5 px-1.5 py-1
            :class="{ 'flex-col! items-start!': stack }"
            class="@2xl:(px-2.5 py-1.5) @6xl:(flex-row items-baseline justify-between gap-2 px-3) short:(flex-row items-baseline justify-between gap-2 py-0.5)"
          >
            <!-- Not shrunk when over the value: WebKit squeezes a fit-width item there below its text. -->
            <span w-fit max-w-full text-muted whitespace-nowrap text-xs truncate :class="{ 'shrink-0': stack }">{{ c.label }}</span>
            <!-- A number takes all the room left (over the label: the card's width; beside it: what the label leaves),
              for FitNumber to tell whether it fits in full. -->
            <span
              v-if="c.full"
              self-stretch font-mono font-semibold min-w-0 text-sm
              class="@2xl:text-base @4xl:text-lg @7xl:text-xl short:text-sm @6xl:(self-auto flex-1 text-right) short:(self-auto flex-1 text-right)"
              :class="[c.bad ? 'text-bad' : c.accent && !c.color ? 'text-accent' : '', { 'self-stretch! flex-none! text-left!': stack }]"
              :style="c.color ? { color: c.color } : undefined"
            ><FitNumber :short="c.text" :full="c.full" :whole="exact.has(c.label)" /></span>
            <span
              v-else
              w-fit max-w-full font-mono font-semibold min-w-0 truncate text-sm
              class="@2xl:text-base @4xl:text-lg @7xl:text-xl short:text-sm"
              :class="[c.bad ? 'text-bad' : c.accent && !c.color ? 'text-accent' : '', { 'shrink-0': stack }]"
              :style="c.color ? { color: c.color } : undefined"
            >{{ c.text }}</span>
          </div>
          <!-- Whole, on a second line where the card is too narrow for it. -->
          <span v-if="c.sub" relative block px-1.5 pb-1 text-xs leading-tight text-muted class="-mt-0.5 @max-xl:hidden @2xl:px-2.5 @6xl:px-3 short:hidden">{{ c.sub }}</span>
        </div>
      </PopoverTrigger>
      <PopoverPortal v-if="more(c)">
        <PopoverContent side="bottom" align="start" :side-offset="4" :collision-padding="8" class="pop" z-50 px-2 py-1 flex flex-col whitespace-nowrap text-xs>
          <span text-muted>{{ c.label }}</span>
          <b font-mono text-strong>{{ c.full ?? c.text }}</b>
          <span v-if="c.sub">{{ c.sub }}</span>
          <span v-if="c.note" text-muted whitespace-normal max-w-72>{{ c.note }}</span>
        </PopoverContent>
      </PopoverPortal>
    </PopoverRoot>
  </section>
</template>
