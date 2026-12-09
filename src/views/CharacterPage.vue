<script setup lang="ts">
// Our character as it is now: its gear in two columns around who it is (name, level, job, combat score), what it is
// doing (and the quest it is on) and where. Dyed gear shows as dyed (colored by the app as the game does, as near as
// known). Under it, the places for the runes and for planning equipment, which are not made yet. What is not known is
// left out, not guessed. What it carries is the bag and storage page.
import { computed, ref } from 'vue'
import RunePanel from '@/components/character/RunePanel.vue'
import Icon from '@/components/Icon.vue'
import MoneyChoices from '@/components/MoneyChoices.vue'
import Modal from '@/components/ui/Modal.vue'
import { iconUrl } from '@/lib/backend'
import {
  ACTIVITIES,
  LEFT,
  type Place,
  RIGHT,
  SLOT_NAMES,
  activeQuest,
  column,
  known,
  others,
  questLine,
  wallet,
} from '@/lib/character'
import { N, t } from '@/lib/i18n'
import { useCurrentCharacter } from '@/lib/currentCharacter'
import { questText } from '@/lib/quests'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import type { Gear } from '@/types'

const names = useNamesStore()
const prefs = usePrefsStore()
const { c, records, progress } = useCurrentCharacter()

/** The places not made yet. */
const TODO = [N('裝備規劃')]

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
const quest = computed(() => {
  const name = c.value?.name ?? progress.progress.characters[0]?.name
  const q = activeQuest(records.value?.quests, (name ? progress.recentQuest[name] : undefined) ?? null)
  return q ? questLine(q, names.names) : null
})

/** Icons the app could not give (the client has none): the slot's letter stands in; not asked for twice. */
const broken = ref(new Set<string>())
const gearIcon = (g: Gear) => {
  const n = names.iconsReady ? names.names.equipmentIcons?.[g.key] : undefined
  // A dyed piece's as dyed (made by the app when first asked for).
  const url = n ? iconUrl('item', g.dye ? `${n}.${g.dye}` : n) : undefined
  return url && !broken.value.has(url) ? url : undefined
}
const failed = (url: string | undefined) => {
  if (url) broken.value = new Set(broken.value).add(url)
}
/** The wallet: the moneys chosen to show (here, or on the settings page), as the game names them. */
const shown = (x: string) => questText(x, names.names.npcs, names.names.questWords ?? {})
const moneyName = (m: { money: number; name: string }) => shown(m.name) || t('貨幣 {key}', { key: m.money })
const moneyIcon = (m: { icon: string; rune: boolean }) => {
  const url = names.iconsReady && m.icon ? iconUrl(m.rune ? 'rune' : 'item', m.icon) : undefined
  return url && !broken.value.has(url) ? url : undefined
}
const money = computed(() =>
  wallet(records.value?.inventory, names.names.moneys ?? {}).filter((m) => !prefs.hiddenMoneys.includes(m.money)),
)
const moneyChoices = ref(false)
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
</script>

<template>
  <main class="page" min-h-0 overflow-auto p-3 max-sm:p-2>
    <p v-if="!known(c)" class="hint" grid place-items-center text-center h-full p-4 data-empty>
      {{ t('還沒有角色資料，換區域或傳送後出現。') }}
    </p>

    <div v-else class="grid gap-3 content-start">
      <!-- Who, and what it wears. -->
      <section
        class="card p-3 grid gap-3 grid-cols-2 md:grid-cols-[minmax(9rem,14rem)_1fr_minmax(9rem,14rem)]"
        data-gear
      >
        <template v-for="(col, side) in [left, right]" :key="side">
          <ul
            grid
            gap-2
            content-start
            :class="side === 0 ? 'md:order-1 order-2' : 'md:order-3 order-3'"
            :data-column="side === 0 ? 'left' : 'right'"
          >
            <li
              v-for="s in col"
              :key="s.slot"
              flex
              items-center
              gap-2
              rounded-lg
              border
              border-line
              bg-raised
              p-1.5
              min-w-0
              :title="s.gear ? gearTip(s.gear) : undefined"
              data-slot
              :data-name="s.slot"
              :data-empty="!s.gear || undefined"
            >
              <img
                v-if="s.gear && gearIcon(s.gear)"
                :src="gearIcon(s.gear)"
                alt=""
                @error="failed(gearIcon(s.gear!))"
                shrink-0
                w-10
                h-10
                rounded-md
                border
                border-line
                bg-bg
                object-contain
                data-gear-icon
              />
              <!-- No icon: the slot's first letter. -->
              <span
                v-else
                grid
                place-items-center
                shrink-0
                w-10
                h-10
                rounded-md
                border
                border-line
                bg-bg
                text-muted
                text-xs
                aria-hidden="true"
              >
                {{ t(SLOT_NAMES[s.slot]).slice(0, 1) }}
              </span>
              <span min-w-0 flex-1>
                <span class="hint" block truncate>{{ t(SLOT_NAMES[s.slot]) }}</span>
                <template v-if="s.gear">
                  <span block text-sm break-words data-gear-name>{{ gearName(s.gear) }}</span>
                  <span flex items-center gap-1.5 text-xs>
                    <b v-if="s.gear.enhance" text-accent tabular-nums data-enhance>+{{ s.gear.enhance }}</b>
                    <span v-if="s.gear.sockets" class="hint" tabular-nums data-sockets
                      >◆ {{ s.gear.socketed }}/{{ s.gear.sockets }}</span
                    >
                    <span v-if="s.gear.rune" class="hint" data-rune>{{ t('符文') }}</span>
                  </span>
                </template>
                <span v-else class="hint" block>{{ c?.equipmentKnown ? t('未裝備') : '—' }}</span>
              </span>
            </li>
          </ul>
        </template>

        <!-- Who it is. -->
        <div
          order-1
          md:order-2
          col-span-2
          md:col-span-1
          grid
          content-start
          justify-items-center
          gap-2
          text-center
          py-2
          data-profile
        >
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
            <span :class="activity.tone" font-semibold data-activity :data-value="c?.activity"
              >● {{ t(activity.text) }}</span
            >
            <span v-if="zoneName" inline-flex items-center gap-1 text-muted data-zone>
              <Icon name="pin" :size="14" />{{ zoneName }}
            </span>
          </p>
          <p v-if="quest" max-w-full text-sm data-quest :title="t('遊戲沒說追蹤哪一個任務：取最近有進度的')">
            <span class="hint">{{ t('任務') }}</span> {{ quest }}
          </p>
          <p v-if="c && !c.equipmentKnown" class="hint" data-gear-unknown>{{ t('裝備在換一次區域後顯示。') }}</p>
          <ul v-if="extra.length" class="hint" data-other-gear>
            <li v-for="g in extra" :key="g.key">
              {{ gearName(g) }}<template v-if="g.enhance"> +{{ g.enhance }}</template>
            </li>
          </ul>
        </div>
      </section>

      <!-- The wallet: which moneys show is chosen here (or on the settings page). -->
      <button
        type="button"
        class="card"
        flex
        flex-wrap
        items-center
        gap-x-3
        gap-y-1
        px-3
        py-2
        text-sm
        text-left
        cursor-pointer
        hover:bg-raised
        :title="t('選擇要顯示的貨幣')"
        data-currencies
        @click="moneyChoices = true"
      >
        <span class="hint">{{ t('貨幣') }}</span>
        <span
          v-for="m in money"
          :key="m.money"
          inline-flex
          items-center
          gap-1
          :title="moneyName(m)"
          data-money
          :data-key="m.money"
        >
          <img v-if="moneyIcon(m)" :src="moneyIcon(m)" alt="" w-5 h-5 object-contain @error="failed(moneyIcon(m))" />
          <span v-else class="hint">{{ moneyName(m) }}</span>
          <span tabular-nums>{{ m.amount.toLocaleString() }}</span>
        </span>
        <span v-if="!money.length" class="hint">—</span>
        <Icon name="settings" :size="14" ml-auto text-muted />
      </button>
      <Modal v-model:open="moneyChoices" :title="t('角色頁的貨幣')" narrow>
        <MoneyChoices />
        <template #actions>
          <button type="button" class="btn" data-money-choices-close @click="moneyChoices = false">
            {{ t('關閉') }}
          </button>
        </template>
      </Modal>
      <!-- Not made yet: the runes, and planning equipment. Nothing is shown in them until they are. -->
      <div grid gap-3 md:grid-cols-2>
        <RunePanel :gear="c?.equipment ?? []" :held="records?.inventory?.socketables ?? []" />
        <section v-for="k in TODO" :key="k" class="card" data-todo :data-todo-name="k">
          <div class="card-head">
            <h2 class="card-title">{{ t(k) }}</h2>
          </div>
          <p class="hint" px-3 pb-3>{{ t('尚未實作') }}</p>
        </section>
      </div>
    </div>
  </main>
</template>
