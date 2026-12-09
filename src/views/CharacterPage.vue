<script setup lang="ts">
// Our character as it is now: its gear in two columns around who it is (name, level, job, combat score), what it is
// doing (and the quest it is on) and where; beside it, what it carries: the bag's and the storages' items and the
// wallet, as last told. Dyed gear shows as dyed (colored by the app as the game does, as near as known). What is not
// known is left out, not guessed.
import { computed, onMounted, ref } from 'vue'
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
  heldItems,
  known,
  loadShare,
  loadText,
  others,
  questLine,
  wallet,
} from '@/lib/character'
import { N, t } from '@/lib/i18n'
import { questText } from '@/lib/quests'
import { useCharacterStore } from '@/stores/character'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import { useProgressStore } from '@/stores/progress'
import type { Gear, Load } from '@/types'

const store = useCharacterStore()
const names = useNamesStore()
const progress = useProgressStore()
const prefs = usePrefsStore()
onMounted(() => progress.load())
const c = computed(() => store.now)
/** What was last told of this character's records (by its name; the newest character's while it is not known). */
const records = computed(() => {
  const all = progress.progress.characters
  return (c.value?.name != null ? all.find((x) => x.name === c.value!.name) : all[0])?.records ?? null
})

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

/** Icons the app could not give (the client has none): the slot's letter or the item's name stands in. */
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
/** An item's or a money's icon (none for one the client has no picture of: it is not asked for twice). */
const itemIcon = (x: { icon: string; rune: boolean }) => {
  const url = names.iconsReady && x.icon ? iconUrl(x.rune ? 'rune' : 'item', x.icon) : undefined
  return url && !broken.value.has(url) ? url : undefined
}

const place = ref<Place>('bag')
const PLACES: { key: Place; text: string }[] = [
  { key: 'bag', text: N('背包') },
  { key: 'accountStorage', text: N('帳號倉庫') },
  { key: 'characterStorage', text: N('角色倉庫') },
]
const items = computed(() => heldItems(records.value?.inventory, place.value, names.names.items ?? {}))
/** As the game shows it: a name can hold the game's markers (a rune's tier). */
const shown = (x: string) => questText(x, names.names.npcs, names.names.questWords ?? {})
const itemName = (x: { key: number; name: string }) => shown(x.name) || t('道具 {key}', { key: x.key })
const moneyName = (m: { money: number; name: string }) => shown(m.name) || t('貨幣 {key}', { key: m.money })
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

const loads = computed(() =>
  [
    { key: 'bag', text: t('背包'), load: c.value?.bag },
    { key: 'account', text: t('帳號倉庫'), load: c.value?.accountStorage },
    { key: 'character', text: t('角色倉庫'), load: c.value?.characterStorage },
  ].filter((x): x is { key: string; text: string; load: Load } => loadText(x.load) != null),
)
const share = (l: Load) => loadShare(l)
const barTone = (s: number | null) =>
  s == null ? 'bg-muted' : s >= 0.9 ? 'bg-bad' : s >= 0.7 ? 'bg-warn' : 'bg-accent'
</script>

<template>
  <main class="page" min-h-0 overflow-auto p-3 max-sm:p-2>
    <p v-if="!known(c)" class="hint" grid place-items-center text-center h-full p-4 data-empty>
      {{ t('還沒有角色資料：進遊戲後換一次區域（或傳送）就會出現。') }}
    </p>

    <div v-else class="grid gap-3 items-start lg:(grid-cols-[minmax(0,1fr)_22rem] h-full)">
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
                  <span block truncate text-sm data-gear-name>{{ gearName(s.gear) }}</span>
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

      <!-- What it carries: the weights, what is in each place and the wallet. -->
      <section class="card lg:(self-stretch min-h-0)" flex flex-col min-w-0 data-items>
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
              <div
                h-full
                rounded-full
                :class="barTone(share(l.load))"
                :style="{ width: `${(share(l.load) ?? 0) * 100}%` }"
              />
            </div>
          </li>
        </ul>
        <div v-if="records?.inventory" flex gap-1 px-3 pb-2 role="tablist" data-places>
          <button
            v-for="p in PLACES"
            :key="p.key"
            type="button"
            role="tab"
            class="btn"
            flex-1
            text-xs
            :aria-selected="place === p.key"
            :class="place === p.key ? 'border-accent text-accent' : ''"
            :data-place="p.key"
            @click="place = p.key"
          >
            {{ t(p.text) }}
          </button>
        </div>
        <!-- As the game's bag: the icon with its count on it, the name under it. Scrolls on its own; the rest stays. -->
        <div v-if="items.length" flex-1 min-h-0 overflow-auto px-3 pb-2 data-item-scroll>
          <ul grid gap-x-1.5 gap-y-2 class="grid-cols-[repeat(auto-fill,minmax(4.25rem,1fr))]" data-item-grid>
            <li
              v-for="x in items"
              :key="x.key"
              grid
              gap-0.5
              min-w-0
              :title="`${itemName(x)} ×${x.count.toLocaleString()}`"
              data-item
              :data-key="x.key"
            >
              <span relative aspect-square rounded-md border border-line bg-bg grid place-items-center overflow-hidden>
                <img
                  v-if="itemIcon(x)"
                  :src="itemIcon(x)"
                  alt=""
                  w-full
                  h-full
                  object-contain
                  @error="failed(itemIcon(x))"
                />
                <span v-else text-xs text-muted truncate px-0.5>{{ itemName(x).slice(0, 2) }}</span>
                <b
                  absolute
                  right-0.5
                  bottom-0
                  text-xs
                  tabular-nums
                  class="drop-shadow-[0_1px_1px_rgba(0,0,0,0.9)]"
                  data-count
                >
                  {{ x.count.toLocaleString() }}
                </b>
              </span>
              <span block truncate text-center text-xs text-muted data-item-name>{{ itemName(x) }}</span>
            </li>
          </ul>
        </div>
        <p v-else class="hint" flex-1 px-3 pb-2 data-items-empty>
          {{ records?.inventory ? t('這裡沒有道具。') : t('道具在角色下次上線後顯示。') }}
        </p>
        <!-- The wallet: which moneys show is chosen here (or on the settings page). -->
        <button
          type="button"
          flex
          flex-wrap
          items-center
          gap-x-3
          gap-y-1
          px-3
          py-2
          border-t
          border-line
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
            <img v-if="itemIcon(m)" :src="itemIcon(m)" alt="" w-5 h-5 object-contain @error="failed(itemIcon(m))" />
            <span v-else class="hint">{{ moneyName(m) }}</span>
            <span tabular-nums>{{ m.amount.toLocaleString() }}</span>
          </span>
          <span v-if="!money.length" class="hint">—</span>
          <Icon name="settings" :size="14" ml-auto text-muted />
        </button>
        <Modal v-model:open="moneyChoices" :title="t('角色資訊的貨幣')" narrow>
          <MoneyChoices />
          <template #actions>
            <button type="button" class="btn" data-money-choices-close @click="moneyChoices = false">
              {{ t('關閉') }}
            </button>
          </template>
        </Modal>
      </section>
    </div>
  </main>
</template>
