<script setup lang="ts">
// Why a hit did what it did: each hit of the player (and their pets) as a dot over the fight (height its
// damage, critical ones in the accent color), and for the one picked (the biggest at first) what was on its
// target and on the player then (with stacks), the stacks it used up and the hits that had put them on (their dots
// in green), and what the player did in the five seconds before. Hits that used up stacks are diamonds.
// Tap or click a dot to pick it; hold a finger and move it to run along the dots; zoom with two fingers or the wheel,
// drag to move along. The damage zooms too: the wheel over its axis (or with alt), two fingers spread up and down;
// a drag moves up and down (lib/chart/timeGestures.ts).
import { computed, ref, shallowRef, useTemplateRef, watch } from 'vue'
import { drawBreaks, drawXLabels, drawYGrid } from '@/lib/chart/axes'
import { useCanvas } from '@/lib/chart/canvas'
import { useTimeGestures, type Point } from '@/lib/chart/timeGestures'
import { panValues, panView, timeAxis, useLocalView, valueAxis, zoomValues, zoomView, type TimeView, type ValueView } from '@/lib/chart/view'
import type { Fight, Who } from '@/lib/analysis'
import { compact, fmt, units } from '@/lib/format'
import HitReceipt from '@/components/analysis/HitReceipt.vue'
import { calcOf, effectSkills, tagName, tagsOf } from '@/lib/hitCalc'
import { BEFORE_SECS, biggest, chainBefore, conversionMap, effectsAt } from '@/lib/hits'
import { alpha, theme } from '@/lib/theme'
import { useNamesStore } from '@/stores/names'
import type { HitLog, HitView } from '@/types'
import { lang, N, t } from '@/lib/i18n'

const props = defineProps<{
  fight: Fight
  who: Who
  log: HitLog
  /** Seconds picked on the DPS chart: hits outside it dimmed. */
  range: [number, number] | null
  /** Name of anyone in the fight (targets too). */
  nameOf: (id: number) => string
  /** One skill's hits only (its ids), the others faint; null for all. */
  skill: { name: string; ids: number[] } | null
  /** Seconds shown (zoomed into), or null for all. */
  view: TimeView | null
  /** Damage shown (zoomed into), or null for the scale of what is in view. */
  yView: ValueView | null
}>()
const emit = defineEmits<{ clearSkill: []; view: [value: TimeView | null]; yView: [value: ValueView | null] }>()
const lv = useLocalView(() => props.view, (v) => emit('view', v))
const ly = useLocalView<ValueView>(() => props.yView, (v) => emit('yView', v))
const names = useNamesStore()

const PAD = { l: 48, r: 10, t: 10, b: 22 }
const canvas = useTemplateRef('canvas')
const picked = shallowRef<HitView | null>(null)
/** The hits looked at: of the skill picked, or all. */
const hits = computed(() => (props.skill ? props.log.hits.filter((h) => props.skill!.ids.includes(h.skill)) : props.log.hits))
watch(hits, (l) => (picked.value = biggest(l)), { immediate: true })

const colorOf = computed(() => new Map((props.who.parts ?? [props.who]).map((w) => [w.id, w.color])))
/** The player and their pets: whose effects come first. */
const mine = computed(() => new Set((props.who.parts ?? [props.who]).map((w) => w.id)))
const conv = computed(() => conversionMap(props.log, mine.value))
/** Stacks the picked hit used up, and the hits that had put them on. */
const used = computed(() => (picked.value ? (conv.value.of.get(picked.value.seq) ?? []) : []))
const sources = computed(() => new Set(used.value.flatMap((c) => c.from.map((f) => f.hit.seq))))
/** Where the stacks the picked hit put on went. */
const into = computed(() => (picked.value ? (conv.value.into.get(picked.value.seq) ?? []) : []))

const end = () => props.fight.duration
const axis = (w = canvas.value?.clientWidth ?? 1) => timeAxis(lv.get(), end(), PAD.l, w - PAD.r)
/** The top of the scale: the biggest hit shown; with `all`, of the whole fight (as far as the values zoom out). */
const peak = (all: boolean) => {
  const [a, z] = (!all && props.view) || [0, Infinity]
  let m = 1
  for (const h of props.log.hits) if (h.t >= a && h.t <= z && h.amount > m) m = h.amount
  return m * 1.08
}
const ymax = computed(() => peak(false))
const ytop = computed(() => peak(true))
const yaxis = (h = canvas.value?.clientHeight ?? 1) => {
  const [lo, hi] = ly.get() ?? [0, ymax.value]
  return valueAxis(lo, hi, PAD.t, h - PAD.t - PAD.b)
}

function dot(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, diamond: boolean) {
  ctx.beginPath()
  if (diamond) {
    r *= 1.5
    ctx.moveTo(x, y - r)
    ctx.lineTo(x + r, y)
    ctx.lineTo(x, y + r)
    ctx.lineTo(x - r, y)
    ctx.closePath()
  } else ctx.arc(x, y, r, 0, Math.PI * 2)
}

const { schedule } = useCanvas(canvas, ({ w, h, begin }) => {
  const ctx = begin()
  const t = theme()
  const ph = h - PAD.t - PAD.b
  const ax = axis(w)
  const X = ax.X
  const ya = yaxis(h)
  const Y = ya.Y
  const plot = { left: PAD.l, right: w - PAD.r, top: PAD.t, height: ph }
  // Where it drew, for tests to find a hit's dot with the chart's own geometry (e2e/lib.ts plotOf): the plot in CSS
  // px of the canvas, as drawn at this size, and the seconds and damage at its edges.
  canvas.value!.dataset.plot = JSON.stringify({ w, h, ...plot, from: ax.from, to: ax.to, lo: ya.lo, hi: ya.hi })
  drawYGrid(ctx, plot, ya.hi, 3, t, ya.lo)
  drawXLabels(ctx, ax.from, ax.to, Math.max(3, Math.floor(w / 70)), X, h - PAD.b + 6, t)
  ctx.save()
  ctx.beginPath()
  // Zoomed into the damage, dots past the plot's top or bottom are cut off.
  if (ly.get()) ctx.rect(PAD.l - 6, PAD.t - 4, w - PAD.l - PAD.r + 12, ph + 8)
  else ctx.rect(PAD.l - 6, 0, w - PAD.l - PAD.r + 12, h - PAD.b)
  ctx.clip()
  drawBreaks(ctx, props.fight.breaks, ax.from, ax.to, X, plot, t)
  const r = props.range
  const src = sources.value
  const of = conv.value.of
  // Ordinary hits under the critical ones, those that led to the one picked on top.
  for (const layer of [0, 1, 2])
    for (const hit of props.log.hits) {
      const lead = src.has(hit.seq)
      if ((lead ? 2 : hit.crit ? 1 : 0) !== layer || hit.t < ax.from - 1 || hit.t > ax.to + 1) continue
      const out = (r && (hit.t < r[0] || hit.t > r[1])) || (props.skill && !props.skill.ids.includes(hit.skill))
      const color = lead ? t.good : hit.crit ? t.accent : (colorOf.value.get(hit.src) ?? t.other)
      ctx.fillStyle = alpha(color, lead ? 1 : out ? 0.15 : hit.crit ? 0.9 : 0.55)
      dot(ctx, X(hit.t), Y(hit.amount), lead ? 3 : hit.crit ? 2.5 : 2, of.has(hit.seq))
      ctx.fill()
    }
  const p = picked.value
  if (p) {
    // A line from each hit that led to it.
    ctx.strokeStyle = alpha(t.good, 0.35)
    ctx.lineWidth = 1
    for (const c of used.value)
      for (const f of c.from) {
        ctx.beginPath()
        ctx.moveTo(X(f.hit.t), Y(f.hit.amount))
        ctx.lineTo(X(p.t), Y(p.amount))
        ctx.stroke()
      }
    ctx.strokeStyle = t.textStrong
    ctx.lineWidth = 2
    ctx.beginPath()
    ctx.arc(X(p.t), Y(p.amount), 5.5, 0, Math.PI * 2)
    ctx.stroke()
  }
  ctx.restore()
})
watch(() => [props.log, props.range, props.skill, props.view, props.yView, picked.value, units.value, props.who, lang.value], schedule)

/** The hit nearest a point (within a finger's width), else none. */
function hitAt(p: Point, touch: boolean): HitView | null {
  const el = canvas.value
  if (!el) return null
  const X = axis().X
  const Y = yaxis().Y
  let best: HitView | null = null,
    dist = (touch ? 24 : 12) ** 2
  for (const h of hits.value) {
    const dx = X(h.t) - p.x
    const dy = Y(h.amount) - p.y
    if (dx * dx + dy * dy < dist) {
      dist = dx * dx + dy * dy
      best = h
    }
  }
  return best
}
const plotWidth = () => Math.max(1, (canvas.value?.clientWidth ?? 0) - PAD.l - PAD.r)
const gestures = useTimeGestures(canvas, {
  zoom: (k, x) => lv.set(zoomView(lv.get(), end(), k, axis().T(x))),
  pan: (dx) => {
    const v = lv.get()
    if (v) lv.set(panView(v, end(), (-dx * (v[1] - v[0])) / plotWidth()))
  },
  zoomY: (k, y) => ly.set(zoomValues(ly.get() ?? [0, ymax.value], ytop.value, k, yaxis().V(y))),
  panY: (dy) => {
    const v = ly.get()
    if (v) ly.set(panValues(v, ytop.value, dy * yaxis().perPx))
  },
  yAxis: PAD.l,
  reset: () => {
    lv.set(null)
    ly.set(null)
  },
  tap: (p, touch) => {
    const h = hitAt(p, touch)
    if (h) picked.value = h
  },
  // A finger held down runs along the dots (a mouse only points).
  hover: (p) => {
    if (!p || !gestures.busy()) return
    const h = hitAt(p, true)
    if (h) picked.value = h
  },
})

const clock = (s: number) => `${Math.floor(s / 60)}:${(s % 60).toFixed(1).padStart(4, '0')}`
const rank = computed(() => (picked.value ? 1 + hits.value.filter((h) => h.amount > picked.value!.amount).length : 0))
const onTarget = computed(() => (picked.value ? effectsAt(props.log, picked.value.dst, picked.value, mine.value, names.buffName) : []))
const onSelf = computed(() => (picked.value ? effectsAt(props.log, picked.value.src, picked.value, mine.value, names.buffName) : []))
/** Rows of effects shown before the rest is asked for (a field boss carries dozens). */
const FEW = 6
const all = ref(false)
watch(picked, () => (all.value = false))
const chain = computed(() => (picked.value ? chainBefore(props.log, picked.value, props.who.uses) : []))
const who = computed(() => props.who.id)
const calc = computed(() => (picked.value ? calcOf(picked.value) : null))
/** Whether the record has receipts at all (older ones do not). */
const hasCalc = computed(() => props.log.hits.some((h) => calcOf(h)))
/** The skill behind each effect, where a receipt names it. */
const skillOf = computed(() => effectSkills(props.log.hits))
/** The hits that led to the one picked, by skill: how many hits and stacks each. */
const usedBySkill = (c: (typeof used.value)[number]) => {
  const by = new Map<string, { hits: number; stacks: number }>()
  for (const f of c.from) {
    const n = names.skillName(f.hit.skill)
    const g = by.get(n) ?? { hits: 0, stacks: 0 }
    g.hits++
    g.stacks += f.stacks
    by.set(n, g)
  }
  return [...by].sort((a, b) => b[1].stacks - a[1].stacks)
}
/** Show a hit: pick it, and bring it into view when zoomed in away from it. */
function show(h: HitView) {
  picked.value = h
  const v = props.view
  if (v && (h.t < v[0] || h.t > v[1])) emit('view', panView(v, end(), h.t - (v[0] + v[1]) / 2))
  const y = props.yView
  if (y && (h.amount < y[0] || h.amount > y[1])) emit('yView', panValues(y, ytop.value, h.amount - (y[0] + y[1]) / 2))
}
</script>

<template>
  <div flex flex-col gap-1.5 pb-2>
    <p v-if="skill" flex items-center gap-1.5 px-3 text-xs>
      <span text-muted>{{ t('analysis.only') }}</span><b text-strong>{{ skill.name }}</b><span text-muted font-mono>{{ t('analysis.hitsN', { n: hits.length }) }}</span>
      <button type="button" class="btn" py-0 text-xs @click="emit('clearSkill')">{{ t('analysis.showAll') }}</button>
    </p>
    <div relative h-40 class="short:h-32">
      <!-- Up and down swipes scroll the page; the rest is the chart's. -->
      <canvas ref="canvas" absolute inset-0 size-full block cursor-pointer touch-pan-y select-none></canvas>
    </div>
    <div v-if="picked" flex flex-col gap-1.5 px-3 text-xs>
      <p flex flex-wrap items-baseline gap-x-2 gap-y-0.5>
        <span font-mono text-muted>{{ clock(picked.t) }}</span>
        <b text-strong text-sm>{{ names.skillName(picked.skill) }}</b>
        <span font-mono text-strong text-sm :title="fmt(picked.amount)">{{ compact(picked.amount) }}</span>
        <span v-if="picked.crit" rounded px-1 bg-accent text-on-accent font-semibold>{{ t('common.crit') }}</span>
        <span v-for="tag in tagsOf(picked)" :key="tag" rounded px-1 bg-raised text-text>{{ tagName(tag) }}</span>
        <span text-muted>→ {{ nameOf(picked.dst) }}</span>
        <span v-if="who !== picked.src" text-muted>{{ t('common.parenthetical', { text: nameOf(picked.src) }) }}</span>
        <span text-muted>{{ skill ? t('analysis.biggestForSkill', { n: rank }) : t('analysis.biggestInFight', { n: rank }) }}</span>
      </p>
      <HitReceipt v-if="calc" :calc="calc" :skill="picked.skill" :amount="picked.amount" :absorbed="picked.absorbed ?? 0" :target="nameOf(picked.dst)" />
      <p v-else-if="hasCalc" text-muted>{{ t('analysis.noBreakdown') }}</p>
      <!-- Stacks it used up, and the hits (green on the chart) that had put them on. -->
      <section v-for="c in used" :key="c.key" rounded-lg border border-good border-opacity-40 px-2 py-1.5 flex flex-col gap-1>
        <h3 flex flex-wrap items-baseline gap-x-1.5>
          <span text-muted>{{ t('analysis.consumed') }}</span><b text-good font-mono>{{ t('analysis.stacksN', { n: c.stacks }) }}</b><b text-strong>{{ names.buffName(c.key) }}</b>
          <span text-muted>{{ t('analysis.fromHits', { n: c.from.length }) }}</span>
        </h3>
        <p flex flex-wrap gap-x-3 gap-y-0.5>
          <span v-for="[n, g] in usedBySkill(c)" :key="n" whitespace-nowrap>
            {{ n }}<span ml-1 text-muted font-mono>{{ t('common.times', { n: g.hits }) }}{{ t('common.sep') }}{{ t('analysis.stacksN', { n: g.stacks }) }}</span>
          </span>
        </p>
        <ol flex flex-col gap-0.5 max-h-40 overflow-auto>
          <li v-for="f in c.from" :key="f.hit.seq">
            <button type="button" flex items-baseline gap-1.5 w-full min-w-0 whitespace-nowrap text-left cursor-pointer class="hover:text-strong" @click="show(f.hit)">
              <span w-12 shrink-0 text-right font-mono text-muted>{{ (f.hit.t - picked.t).toFixed(1) }}s</span>
              <span shrink-0 text-text>{{ names.skillName(f.hit.skill) }}</span>
              <span shrink-0 font-mono :class="f.hit.crit ? 'text-accent' : 'text-muted'">{{ compact(f.hit.amount) }}</span>
              <b shrink-0 font-mono text-good>+{{ t('analysis.stacksN', { n: f.stacks }) }}</b>
            </button>
          </li>
        </ol>
      </section>
      <!-- Stacks it put on that a later hit used up. -->
      <p v-for="(x, i) in into" :key="'i' + i" flex flex-wrap items-baseline gap-x-1.5>
        <span text-muted>{{ t('analysis.stackedHit') }}</span><b font-mono text-good>{{ t('analysis.stacksN', { n: x.stacks }) }}</b><span>{{ names.buffName(x.key) }}</span>
        <span text-muted>{{ t('analysis.atTimeBy', { time: clock(x.hit.t) }) }}</span>
        <button type="button" class="btn" py-0 text-xs @click="show(x.hit)">{{ names.skillName(x.hit.skill) }} {{ compact(x.hit.amount) }}</button>
        <span text-muted>{{ t('analysis.consumed') }}</span>
      </p>
      <!-- Side by side where there is room: the effects as wide as their lines, the chain before the hit what is left
           (16 rem at least, so each of its lines stays one line); what does not fit goes under. -->
      <div flex flex-wrap gap-x-4 gap-y-2>
        <section v-for="[title, list, none] in [[N('analysis.target'), onTarget, N('analysis.noEffects')], [N('analysis.yourself'), onSelf, N('analysis.noEffects')]] as const" :key="title" min-w-0 max-w-full>
          <h3 text-muted font-medium mb-0.5>{{ t(title) }}</h3>
          <p v-if="!log.hasEffects" text-muted>{{ t('analysis.noEffectData') }}</p>
          <p v-else-if="!list.length" text-muted>{{ t(none) }}</p>
          <ul v-else flex flex-col gap-0.5>
            <li v-for="e in all ? list : list.slice(0, FEW)" :key="e.name" flex items-baseline gap-1.5 min-w-0>
              <span min-w-0 truncate :class="e.mine ? 'text-text' : 'text-muted'" :title="e.name">{{ e.name }}</span>
              <b v-if="e.stacks > 1" shrink-0 font-mono text-strong whitespace-nowrap>{{ t('analysis.stacksN', { n: e.stacks }) }}</b>
              <span v-if="skillOf.has(e.key)" shrink-0 text-muted whitespace-nowrap>← {{ names.skillName(skillOf.get(e.key)!) }}</span>
              <span v-if="e.count > 1" shrink-0 font-mono text-muted whitespace-nowrap :title="t('analysis.sameNameEffects', { n: e.count })">{{ t('common.times', { n: e.count }) }}</span>
              <span v-if="!e.mine" shrink-0 text-muted whitespace-nowrap>{{ t('analysis.others') }}</span>
              <span v-if="e.endedBy" shrink-0 text-accent whitespace-nowrap>{{ t('analysis.goneAfterHit') }}</span>
            </li>
            <li v-if="!all && list.length > FEW">
              <button type="button" class="btn-ghost" @click="all = true">{{ t('analysis.more', { n: list.length - FEW }) }}</button>
            </li>
          </ul>
        </section>
        <section min-w-0 flex-1 basis-64 data-before>
          <h3 text-muted font-medium mb-0.5>{{ t('analysis.secondsBefore', { n: BEFORE_SECS }) }}</h3>
          <p v-if="!chain.length" text-muted>{{ t('analysis.noOtherActions') }}</p>
          <ol v-else flex flex-col gap-0.5>
            <!-- One line each: the skill and the damage whole; only the target is cut short, when nothing else is left. -->
            <li v-for="(c, i) in chain" :key="i" flex items-baseline gap-1.5 min-w-0 whitespace-nowrap>
              <span w-10 shrink-0 text-right font-mono text-muted>{{ c.dt.toFixed(1) }}s</span>
              <template v-if="c.use">
                <span shrink-0 text-muted>{{ t('analysis.cast') }}</span>
                <span min-w-0 truncate text-text :title="c.use">{{ c.use }}</span>
              </template>
              <template v-else-if="c.hit">
                <span shrink-0 :class="sources.has(c.hit.seq) ? 'text-good' : 'text-text'">{{ names.skillName(c.hit.skill) }}</span>
                <span shrink-0 font-mono :class="c.hit.crit ? 'text-accent' : 'text-muted'" :title="fmt(c.hit.amount)">{{ compact(c.hit.amount) }}</span>
                <span v-if="c.hit.dst !== picked.dst" min-w-0 text-muted truncate :title="nameOf(c.hit.dst)">→ {{ nameOf(c.hit.dst) }}</span>
              </template>
            </li>
          </ol>
        </section>
      </div>
    </div>
  </div>
</template>
