<script setup lang="ts">
// Our character as it is now: its gear in two columns around who it is (name, level, job, combat score), what it is
// doing and where; beside it, what it carries. Gear icons are placeholders, and the item panel and the currencies
// are shells for now (filled once the bag's contents are read). What is not known is left out, not guessed.
import { computed } from 'vue'
import Icon from '@/components/Icon.vue'
import { iconUrl } from '@/lib/backend'
import { ACTIVITIES, LEFT, RIGHT, SLOT_NAMES, column, known, loadShare, loadText, others } from '@/lib/character'
import { t } from '@/lib/i18n'
import { useCharacterStore } from '@/stores/character'
import { useNamesStore } from '@/stores/names'
import type { Gear, Load } from '@/types'

const store = useCharacterStore()
const names = useNamesStore()
const c = computed(() => store.now)

const left = computed(() => column(c.value, LEFT))
const right = computed(() => column(c.value, RIGHT))
const extra = computed(() => others(c.value))

const jobName = computed(() => (c.value?.job != null ? names.names.jobs[c.value.job] : undefined))
const jobIcon = computed(() => {
  const n = names.iconsReady && c.value?.job != null ? names.names.jobIcons[c.value.job] : undefined
  return n ? iconUrl('job', n) : undefined
})
const zoneName = computed(() => {
  const z = c.value?.zone
  if (z == null) return undefined
  return names.zoneName(z) ?? (z ? t('區域 {key}', { key: z }) : t('未知區域'))
})
const activity = computed(() => ACTIVITIES[c.value?.activity ?? 'unknown'])

const gearName = (g: Gear) => names.names.equipment[g.key] || t('裝備 {key}', { key: g.key })
/** Everything known of a piece, for its tooltip. */
const gearTip = (g: Gear) =>
  [
    gearName(g),
    g.enhance ? `+${g.enhance}` : null,
    t('屬性 {n}（基本 {base}）', { n: g.attribute.toLocaleString(), base: g.baseAttribute.toLocaleString() }),
    g.durability != null ? t('耐久 {n}', { n: g.durability }) : null,
    g.sockets ? t('鑲嵌 {n}/{max}', { n: g.socketed, max: g.sockets }) : null,
    g.amplify ? t('增幅 {n}', { n: g.amplify }) : null,
    g.rune ? t('已刻符文') : null,
    g.enchanted ? t('已附魔') : null,
  ]
    .filter(Boolean)
    .join('\n')

const loads = computed(() =>
  [
    { key: 'bag', text: t('背包'), load: c.value?.bag },
    { key: 'account', text: t('帳號倉庫'), load: c.value?.accountStorage },
    { key: 'character', text: t('角色倉庫'), load: c.value?.characterStorage },
  ].filter((x): x is { key: string; text: string; load: Load } => loadText(x.load) != null),
)
const share = (l: Load) => loadShare(l)
const barTone = (s: number | null) => (s == null ? 'bg-muted' : s >= 0.9 ? 'bg-bad' : s >= 0.7 ? 'bg-warn' : 'bg-accent')
</script>

<template>
  <main class="page" min-h-0 overflow-auto p-3 max-sm:p-2>
    <p v-if="!known(c)" class="hint" grid place-items-center text-center h-full p-4 data-empty>
      {{ t('還沒有角色資料：進遊戲後換一次區域（或傳送）就會出現。') }}
    </p>

    <div v-else class="grid gap-3 items-start lg:grid-cols-[minmax(0,1fr)_20rem]">
      <!-- Who, and what it wears. -->
      <section class="card p-3 grid gap-3 grid-cols-2 md:grid-cols-[minmax(9rem,14rem)_1fr_minmax(9rem,14rem)]" data-gear>
        <template v-for="(col, side) in [left, right]" :key="side">
          <ul
            grid gap-2 content-start
            :class="side === 0 ? 'md:order-1 order-2' : 'md:order-3 order-3'"
            :data-column="side === 0 ? 'left' : 'right'"
          >
            <li
              v-for="s in col"
              :key="s.slot"
              flex items-center gap-2 rounded-lg border border-line bg-raised p-1.5 min-w-0
              :title="s.gear ? gearTip(s.gear) : undefined"
              data-slot
              :data-name="s.slot"
              :data-empty="!s.gear || undefined"
            >
              <!-- Placeholder: the game's icon is not drawn yet. -->
              <span
                grid place-items-center shrink-0 w-10 h-10 rounded-md border border-line bg-bg text-muted text-xs
                aria-hidden="true"
              >
                {{ t(SLOT_NAMES[s.slot]).slice(0, 1) }}
              </span>
              <span min-w-0 flex-1>
                <span class="hint" block truncate>{{ t(SLOT_NAMES[s.slot]) }}</span>
                <template v-if="s.gear">
                  <span block truncate text-sm data-gear-name>{{ gearName(s.gear) }}</span>
                  <span flex items-center gap-1.5 text-xs>
                    <b v-if="s.gear.enhance" text-accent tabular-nums data-enhance>+{{ s.gear.enhance }}</b>
                    <span v-if="s.gear.sockets" class="hint" tabular-nums data-sockets>◆ {{ s.gear.socketed }}/{{ s.gear.sockets }}</span>
                    <span v-if="s.gear.rune" class="hint" data-rune>{{ t('符文') }}</span>
                  </span>
                </template>
                <span v-else class="hint" block>{{ c?.equipmentKnown ? t('未裝備') : '—' }}</span>
              </span>
            </li>
          </ul>
        </template>

        <!-- Who it is. -->
        <div order-1 md:order-2 col-span-2 md:col-span-1 grid content-start justify-items-center gap-2 text-center py-2 data-profile>
          <span grid place-items-center w-24 h-24 rounded-full border border-line bg-bg overflow-hidden>
            <img v-if="jobIcon" :src="jobIcon" alt="" w-16 h-16 object-contain />
            <Icon v-else name="person" :size="40" />
          </span>
          <h2 text-lg font-semibold data-name>{{ c?.name ?? t('（還不知道名字）') }}</h2>
          <p text-sm text-muted>
            <span v-if="c?.level != null" tabular-nums data-level>Lv.{{ c.level }}</span>
            <span v-if="c?.level != null && jobName"> · </span>
            <span v-if="jobName" data-job>{{ jobName }}</span>
          </p>
          <p v-if="c?.combatScore != null" data-combat-score>
            <span class="hint" block>{{ t('戰鬥力') }}</span>
            <span text-2xl font-semibold tabular-nums>{{ c.combatScore.toLocaleString() }}</span>
          </p>
          <p flex flex-wrap justify-center items-center gap-x-3 gap-y-1 text-sm>
            <span :class="activity.tone" font-semibold data-activity :data-value="c?.activity">● {{ t(activity.text) }}</span>
            <span v-if="zoneName" inline-flex items-center gap-1 text-muted data-zone>
              <Icon name="pin" :size="14" />{{ zoneName }}
            </span>
          </p>
          <p v-if="c && !c.equipmentKnown" class="hint" data-gear-unknown>{{ t('裝備在換一次區域後顯示。') }}</p>
          <ul v-if="extra.length" class="hint" data-other-gear>
            <li v-for="g in extra" :key="g.key">{{ gearName(g) }}<template v-if="g.enhance"> +{{ g.enhance }}</template></li>
          </ul>
        </div>
      </section>

      <!-- What it carries: the weights now; the items and currencies once the bag's contents are read. -->
      <section class="card" flex flex-col min-w-0 data-items>
        <div class="card-head">
          <h2 class="card-title">{{ t('道具') }}</h2>
        </div>
        <ul v-if="loads.length" px-3 pb-2 grid gap-2 data-loads>
          <li v-for="l in loads" :key="l.key" :data-load="l.key">
            <div flex justify-between text-xs>
              <span text-muted>{{ l.text }}</span>
              <span tabular-nums>{{ loadText(l.load) }}</span>
            </div>
            <div h-1.5 rounded-full bg-bg overflow-hidden mt-1>
              <div h-full rounded-full :class="barTone(share(l.load))" :style="{ width: `${(share(l.load) ?? 0) * 100}%` }" />
            </div>
          </li>
        </ul>
        <div mx-3 mb-2 grid grid-cols-6 gap-1.5 data-item-grid>
          <span v-for="i in 24" :key="i" aspect-square rounded-md border border-dashed border-line />
        </div>
        <p class="hint" px-3 pb-2 data-items-later>{{ t('道具清單之後會接上。') }}</p>
        <div mt-auto flex items-center gap-3 px-3 py-2 border-t border-line class="hint" data-currencies>
          <span>{{ t('貨幣') }}</span>
          <span>—</span>
        </div>
      </section>
    </div>
  </main>
</template>
