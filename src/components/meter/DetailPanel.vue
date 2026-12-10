<script setup lang="ts">
// Damage by skill, or by target, of the actor selected in the ranking (or of everyone in it).
import { computed, ref } from 'vue'
import IconOrSlot from '@/components/IconOrSlot.vue'
import Icon from '@/components/Icon.vue'
import LabelSwitch from '@/components/LabelSwitch.vue'
import { compact, fmt, pct } from '@/lib/format'
import { mix } from '@/lib/theme'
import { useMeterStore } from '@/stores/meter'
import { useNamesStore } from '@/stores/names'
import { N, t, type Key } from '@/lib/i18n'

type Tab = 'skills' | 'targets'
const HEADS: Record<Tab, Key[]> = {
  skills: [N('common.skill'), N('common.damage'), N('meter.uses'), N('common.crit'), N('analysis.strongHit'), N('analysis.rapid'), N('analysis.doubleHit'), N('common.avg'), N('common.max')],
  targets: [N('common.target'), N('common.damage')],
}

const meter = useMeterStore()
const names = useNamesStore()
const targets = ref(false)
const tab = computed<Tab>(() => (targets.value ? 'targets' : 'skills'))
const actor = computed(() => meter.selectedActor)
// Without a selected actor, everyone in the ranking is summed.
const sources = computed(() => (actor.value ? [actor.value] : meter.actors))
const panes = computed<Tab[]>(() => [tab.value])
const title = computed(() => {
  const name = actor.value ? names.actorName(actor.value) : ''
  if (tab.value === 'skills') return actor.value ? t('meter.ownerSkills', { name }) : t('meter.teamSkillBreakdown')
  return actor.value ? t('meter.ownerTargets', { name }) : t('meter.teamTargetBreakdown')
})

interface Row {
  key: string | number
  name: string
  slot?: string
  /** owner's color (skills; targets of one actor) and name (skills) */
  color?: string
  owner?: string
  icon?: string
  total: number
  extra: string[]
}

function rowsOf(kind: Tab): Row[] {
  const list = sources.value
  if (!list.length) return []
  if (kind === 'targets') {
    const t = new Map<number, { total: number; kind: number | null }>()
    for (const a of list)
      for (const [id, total, kind] of a.targets) {
        const g = t.get(id)
        if (g) g.total += total
        else t.set(id, { total, kind })
      }
    return [...t]
      .sort((x, y) => y[1].total - x[1].total)
      .map(([id, g]) => ({ key: id, name: names.targetName(id, g.kind), color: actor.value ? meter.colorOf(actor.value) : undefined, total: g.total, extra: [] }))
  }
  // Variants of one skill share its name; show them as one row.
  const m = new Map<string, { name: string; color: string; owner: string; total: number; hits: number; crits: number; powerful: number; rapid: number; double: number; max: number; slot?: string; icon?: string }>()
  // Kept apart per actor, so each row has one owner.
  for (const a of list)
    for (const s of a.skills) {
      const name = names.skillName(s.id)
      const key = `${a.id}:${name}`
      const g = m.get(key)
      if (!g) m.set(key, { name, color: meter.colorOf(a), owner: names.actorName(a), total: s.total, hits: s.hits, crits: s.crits, powerful: s.powerful, rapid: s.rapid, double: s.double, max: s.max, slot: names.skillSlot(s.id), icon: names.skillIcon(s.id) })
      else {
        g.slot ??= names.skillSlot(s.id)
        g.icon ??= names.skillIcon(s.id)
        g.total += s.total
        g.hits += s.hits
        g.crits += s.crits
        g.powerful += s.powerful
        g.rapid += s.rapid
        g.double += s.double
        g.max = Math.max(g.max, s.max)
      }
    }
  return [...m]
    .sort((x, y) => y[1].total - x[1].total)
    .map(([key, s]) => ({
      key,
      name: s.name,
      color: s.color,
      owner: s.owner,
      slot: s.slot,
      icon: s.icon,
      total: s.total,
      extra: [fmt(s.hits), ...[s.crits, s.powerful, s.rapid, s.double].map((n) => (s.hits ? pct(n / s.hits) : '—')), compact(s.total / s.hits), compact(s.max)],
    }))
}

/** A bar in its owner's color, darker at its start (as the accent bars of rows with no one owner). */
const bar = (c: string) => ({ background: `linear-gradient(to right, ${mix(c, '#000000', 0.3)}, ${c})` })

const TH = 'sticky top-0 z-1 bg-panel font-medium text-left whitespace-nowrap px-2 py-1 short:py-0.5 after:(content-empty absolute inset-x-0 bottom-0 h-px bg-line) @max-xl:px-1'
const TD = 'px-2 py-0.5 border-b border-line/60 whitespace-nowrap overflow-hidden text-ellipsis @max-xl:px-1'
// Names on one line, as wide as they are (so the damage bar never squeezes the column below them), up to a cap;
// one longer is cut short with …, whole in its tooltip.
const WRAP = 'w-max max-w-32 truncate @md:max-w-40'
// The skill icon's width is a minimum too: Safari leaves an image out of the column's width (as if it could shrink
// to nothing), and the name was cut by as much.
const ICON = 'shrink-0 size-5 min-w-5'
/** Name, damage and share stay; the rest only where the panel is wide enough (by its own width: a phone, or a small or split window). */
const EXTRA = 'w-px text-right font-mono @max-xl:hidden'

const views = computed(() => {
  const total = sources.value.reduce((s, a) => s + a.total, 0) || 1
  return panes.value.map((kind) => {
    const rows = rowsOf(kind)
    const top = Math.max(1, ...rows.map((r) => r.total))
    // What the view's lists leave out of each actor (core of the meter: meter/src/view.rs).
    const leftOut = sources.value.reduce((s, a) => s + (kind === 'skills' ? a.skillsLeftOut : a.targetsLeftOut), 0)
    return { kind, leftOut, rows: rows.map((r) => ({ ...r, width: (r.total / top) * 100 + '%', amount: fmt(r.total), share: pct(r.total / total) })) }
  })
})
</script>

<template>
  <section class="card @container" flex flex-col overflow-hidden>
    <div class="card-head">
      <h2 class="card-title" flex items-center gap-1 min-w-0>
        <span>{{ title }}</span>
        <button v-if="actor" type="button" class="btn-ghost pointer-coarse:(min-w-8 min-h-8)" h-5 px-1 rounded-full :title="t('meter.clearFilterTitle')" :aria-label="t('meter.clearFilter')" @click="meter.selected = null"><Icon name="close" :size="10" /></button>
      </h2>
      <LabelSwitch v-model="targets" :off-text="t('common.skill')" :on-text="t('common.target')" :label="t('meter.switchBreakdown')" :title="t('meter.breakdownToggle')" />
    </div>
    <div v-for="v in views" :key="v.kind" overflow-auto min-h-0 class="max-sm:max-h-96 short:max-h-60">
      <!-- Columns fit their content; the damage bar takes the rest. Header cells stick on their own (a sticky
           header row leaves a gap on iOS); the line under them is drawn inside, so it moves with them. -->
      <table w-full text-xs class="border-separate border-spacing-0" data-detail-table>
        <thead>
          <tr text-muted>
            <th v-for="(h, i) in HEADS[v.kind]" :key="h" :class="[TH, i === 0 ? 'w-px' : i === 1 ? '' : EXTRA]">{{ t(h) }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="r in v.rows" :key="r.key">
            <td :class="[TD, 'w-px']">
              <span v-if="v.kind === 'skills'" flex items-center gap-1 min-w-0>
                <b
                  v-if="r.slot"
                  shrink-0 size-4 rounded text-center font-mono font-semibold leading-4 text-bg
                  :style="{ background: r.color }"
                  :title="r.owner"
                >{{ r.slot }}</b>
                <b v-else shrink-0 size-3 min-w-3 mx-0.5 rounded border-2 :style="{ borderColor: r.color }" :title="r.owner"></b>
                <IconOrSlot v-if="names.iconShown(r.icon)" :class="ICON" rounded-full :src="r.icon" />
                <i v-else-if="names.iconsReady" :class="ICON"></i>
                <span :class="WRAP" :title="r.name">{{ r.name }}</span>
              </span>
              <span v-else block :class="WRAP" :title="r.name">{{ r.name }}</span>
            </td>
            <td :class="TD" pr-1>
              <div relative flex justify-between h-5 rounded bg-raised overflow-hidden font-mono leading-5 text-shadow-sm>
                <i absolute inset-y-0 left-0 rounded transition-all duration-100 ease-linear :class="{ 'bg-gradient-to-r from-accent-2 to-accent': !r.color }" :style="[{ width: r.width }, r.color ? bar(r.color) : {}]"></i>
                <span relative px-1 text-strong>{{ r.amount }}</span>
                <!-- Share at the bar's right end. -->
                <em relative px-1 not-italic text-strong opacity-80>{{ r.share }}</em>
              </div>
            </td>
            <td v-for="(x, i) in r.extra" :key="i" :class="[TD, EXTRA]">{{ x }}</td>
          </tr>
        </tbody>
      </table>
      <p v-if="v.leftOut" class="hint" px-2 py-1 data-left-out>{{ t(v.kind === 'skills' ? 'meter.skillsLeftOut' : 'meter.targetsLeftOut', { n: fmt(v.leftOut) }) }}</p>
      <p v-if="!v.rows.length" class="empty">{{ t('meter.waitingData') }}</p>
    </div>
  </section>
</template>