<script setup lang="ts">
// Each skill's damage over the span in view, biggest first, one row each as on the meter's skill table: the
// name on one line, a bar in its player's color with the damage and share on it, then uses, hits, critical
// rate, average and biggest hit, as many as the panel is wide enough for. A name too long ends in an
// ellipsis (all of it in the title), so the table never grows past the panel. Skills that did damage without
// being used are marked in the uses column as set off by something else (passives, effects over time).
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui'
import { computed } from 'vue'
import IconOrSlot from '@/components/IconOrSlot.vue'
import type { SkillRow } from '@/lib/analysis'
import { compact, fmt, pct } from '@/lib/format'
import SkillMark from './SkillMark.vue'
import { mix } from '@/lib/theme'
import { useNamesStore } from '@/stores/names'
import { N, t } from '@/lib/i18n'

const props = defineProps<{ rows: SkillRow[]; /** Everyone's skills: a tap on the color mark names the owner (touch screens have no hover). */ owners: boolean; /** The whole fight (not a span). */ whole: boolean }>()
/** A row tapped: its skill's hits one by one. */
const emit = defineEmits<{ pick: [row: SkillRow] }>()
const names = useNamesStore()

const TH = 'sticky top-0 z-1 bg-panel font-medium text-left whitespace-nowrap px-2 py-1 short:py-0.5 after:(content-empty absolute inset-x-0 bottom-0 h-px bg-line) @max-xl:px-1'
const TD = 'px-2 py-0.5 border-b border-line/60 whitespace-nowrap @max-xl:px-1'
const NUM = 'w-px text-right font-mono'
/** Columns after the bar, and from what panel width each shows. */
const COLS = [
  { head: N('analysis.cast'), hide: '' },
  { head: N('common.crit'), hide: '' },
  { head: N('common.max'), hide: '@max-md:hidden' },
  { head: N('common.hits'), hide: '@max-lg:hidden' },
  { head: N('common.avg'), hide: '@max-lg:hidden' },
]

/** A bar in its owner's color, darker at its start (as on the meter's skill table). */
const bar = (c: string) => ({ background: `linear-gradient(to right, ${mix(c, '#000000', 0.3)}, ${c})` })

const items = computed(() => {
  const top = Math.max(1, ...props.rows.map((r) => r.dmg))
  return props.rows.map((r) => ({
    ...r,
    slot: r.ids.map(names.skillSlot).find((x) => x),
    icon: r.ids.map(names.skillIcon).find((x) => x),
    width: (r.dmg / top) * 100 + '%',
    auto: r.uses === 0 && props.whole,
    cells: [r.uses === null ? '—' : fmt(r.uses), r.hits ? pct(r.crit) : '—', r.max === null ? '—' : compact(r.max), fmt(r.hits), compact(r.avg)],
  }))
})
</script>

<template>
  <div class="@container">
    <table w-full text-xs class="border-separate border-spacing-0" data-detail-table>
      <thead>
        <tr text-muted>
          <th :class="[TH, 'w-px']">{{ t('common.skill') }}</th>
          <th :class="TH">{{ t('common.damage') }}</th>
          <th v-for="c in COLS" :key="c.head" :class="[TH, NUM, c.hide]">{{ t(c.head) }}</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="r in items" :key="r.key" :title="owners ? t('analysis.ownerTapSeeEach', { owner: r.owner }) : t('analysis.tapSeeEach')" tabindex="0" cursor-pointer hover:bg-hover @click="emit('pick', r)" @keydown.enter="emit('pick', r)">
          <td :class="[TD, 'w-px']">
            <span flex items-center gap-1>
              <PopoverRoot v-if="owners">
                <PopoverTrigger as-child>
                  <button type="button" shrink-0 flex cursor-pointer rounded relative @click.stop class="after:(content-empty absolute -inset-x-1 -inset-y-1.5)" :aria-label="t('analysis.ownerSkill', { owner: r.owner })"><SkillMark :keycap="r.slot" :color="r.color" /></button>
                </PopoverTrigger>
                <PopoverPortal>
                  <PopoverContent side="top" align="start" :side-offset="4" :collision-padding="8" class="pop" z-50 px-2 py-1 whitespace-nowrap :style="{ color: r.color }">{{ r.owner }}</PopoverContent>
                </PopoverPortal>
              </PopoverRoot>
              <SkillMark v-else :keycap="r.slot" :color="r.color" />
              <!-- min-w: Safari leaves an image out of the column's width otherwise, and the name is cut by as much. -->
              <IconOrSlot :src="r.icon" shrink-0 size-4 min-w-4 rounded-full><i v-if="r.icon" shrink-0 size-4 min-w-4></i></IconOrSlot>
              <span max-w-28 truncate text-text class="@max-xs:max-w-20 @md:max-w-48" :title="r.name">{{ r.name }}</span>
            </span>
          </td>
          <td :class="TD" pr-1>
            <div relative flex justify-between min-w-20 h-5 rounded bg-raised overflow-hidden font-mono leading-5 text-shadow-sm>
              <i absolute inset-y-0 left-0 rounded :style="[{ width: r.width }, bar(r.color)]"></i>
              <span relative px-1 text-strong>{{ compact(r.dmg) }}</span>
              <em relative px-1 not-italic text-strong opacity-80>{{ pct(r.share) }}</em>
            </div>
          </td>
          <td v-for="(x, i) in r.cells" :key="i" :class="[TD, NUM, COLS[i]!.hide]">
            <!-- Damage without uses: set off by something else. -->
            <span v-if="i === 0 && r.auto" font-sans text-muted :title="t('analysis.noCastRecord')">{{ t('settings.general.auto') }}</span>
            <template v-else>{{ x }}</template>
          </td>
        </tr>
      </tbody>
    </table>
    <p v-if="!rows.length" class="empty">{{ t('analysis.noDamageInSpan') }}</p>
  </div>
</template>
