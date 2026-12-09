<script setup lang="ts">
// What the character carries, as last told: the wallet, how heavy the bag and the two storages are (three bars side
// by side, or the rings of the daily page where the items keep room under them), and what is in each, the game's way (the
// icon with its count, the name under it). The fourth tab is the materials the followed barter products still need.
// A wide window gives the page its whole height and the items scroll by themselves; a phone scrolls the page.
import { computed, ref, useTemplateRef } from 'vue'
import NeedsList from '@/components/barter/NeedsList.vue'
import Icon from '@/components/Icon.vue'
import MoneyChoices from '@/components/MoneyChoices.vue'
import ProgressRing from '@/components/progress/ProgressRing.vue'
import Modal from '@/components/ui/Modal.vue'
import { iconUrl } from '@/lib/backend'
import { type Place, heldItems, known, loadShare, loadText, wallet } from '@/lib/character'
import { useBarterNeeds } from '@/lib/barterNeeds'
import { useCurrentCharacter } from '@/lib/currentCharacter'
import { useRingFit } from '@/lib/ringFit'
import { N, t } from '@/lib/i18n'
import { questText } from '@/lib/quests'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import type { Load } from '@/types'

const names = useNamesStore()
const prefs = usePrefsStore()
const { c, told, records, progress } = useCurrentCharacter()

/** Icons the app could not give (the client has none): the item's name stands in; not asked for twice. */
const broken = ref(new Set<string>())
const itemIcon = (x: { icon: string; rune: boolean }) => {
  const url = names.iconsReady && x.icon ? iconUrl(x.rune ? 'rune' : 'item', x.icon) : undefined
  return url && !broken.value.has(url) ? url : undefined
}
const failed = (url: string | undefined) => {
  if (url) broken.value = new Set(broken.value).add(url)
}

type Tab = Place | 'needs'
const tab = ref<Tab>('bag')
const TABS: { key: Tab; text: string }[] = [
  { key: 'bag', text: N('背包') },
  { key: 'accountStorage', text: N('帳號倉庫') },
  { key: 'characterStorage', text: N('角色倉庫') },
  { key: 'needs', text: N('缺少的材料') },
]
const items = computed(() =>
  tab.value === 'needs' ? [] : heldItems(records.value?.inventory, tab.value, names.names.items ?? {}),
)
/** As the game shows it: a name can hold the game's markers (a rune's tier). */
const shown = (x: string) => questText(x, names.names.npcs, names.names.questWords ?? {})
const itemName = (x: { key: number; name: string }) => shown(x.name) || t('道具 {key}', { key: x.key })
const moneyName = (m: { money: number; name: string }) => shown(m.name) || t('貨幣 {key}', { key: m.money })
const money = computed(() =>
  wallet(records.value?.inventory, names.names.moneys ?? {}).filter((m) => !prefs.hiddenMoneys.includes(m.money)),
)
const moneyChoices = ref(false)

const chars = computed(() => progress.progress.characters)
const { inventory, lacking, unknown } = useBarterNeeds(told, chars)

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
const ringTone = (s: number | null) =>
  s == null ? 'var(--colors-muted)' : s >= 0.9 ? 'var(--colors-bad)' : s >= 0.7 ? 'var(--colors-warn)' : undefined
const percent = (s: number | null) => (s == null ? '?' : `${Math.round(s * 100)}%`)
/** Rings while the items keep room under them; where they would not, bars (lib/ringFit.ts, as the daily page's cards). */
const page = useTemplateRef<HTMLElement>('page')
const area = useTemplateRef<HTMLElement>('area')
const compact = useRingFit(page, area, () => loads.value.length)
</script>

<template>
  <main ref="page" class="page" min-h-0 overflow-auto p-3 max-sm:p-2>
    <p v-if="!known(c)" class="hint" grid place-items-center text-center h-full p-4 data-empty>
      {{ t('還沒有角色資料，換區域或傳送後出現。') }}
    </p>

    <!-- A wide window: the card is as tall as the page and its items scroll. A phone: it is as tall as it needs. -->
    <section v-else class="card" flex flex-col min-w-0 md:h-full md:min-h-0 data-items>
      <div class="card-head">
        <h2 class="card-title">{{ t('道具') }}</h2>
      </div>
      <!-- The wallet: which moneys show is chosen here (or on the settings page). -->
      <button
        type="button"
        flex
        flex-wrap
        items-center
        gap-x-3
        gap-y-1
        mx-3
        mb-2
        px-2
        py-1.5
        rounded-lg
        border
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
      <Modal v-model:open="moneyChoices" :title="t('道具頁的貨幣')" narrow>
        <MoneyChoices />
        <template #actions>
          <button type="button" class="btn" data-money-choices-close @click="moneyChoices = false">
            {{ t('關閉') }}
          </button>
        </template>
      </Modal>

      <!-- The weights: three side by side, as bars, or as the daily page's rings where the items keep room under them. -->
      <ul v-if="loads.length && !compact" px-3 pb-2 grid grid-cols-3 gap-2 data-loads data-rings>
        <ProgressRing
          v-for="l in loads"
          :key="l.key"
          :title="l.text"
          :count="l.load.weight ?? 0"
          :goal="l.load.capacity ?? 0"
          :label="percent(share(l.load))"
          :sub="loadText(l.load) ?? ''"
          :color="ringTone(share(l.load))"
          :data-load="l.key"
        />
      </ul>
      <ul v-else-if="loads.length" px-3 pb-2 grid grid-cols-3 gap-3 data-loads data-bars>
        <li v-for="l in loads" :key="l.key" min-w-0 :data-load="l.key">
          <div flex flex-wrap justify-between gap-x-1 max-sm:flex-col text-xs>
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

      <div class="tab-bar" mb-2 role="tablist" data-places>
        <button
          v-for="p in TABS"
          :key="p.key"
          type="button"
          role="tab"
          class="tab-item"
          :aria-selected="tab === p.key"
          :data-place="p.key"
          @click="tab = p.key"
        >
          {{ t(p.text) }}
          <b v-if="p.key === 'needs' && inventory && lacking.length" ml-1 text-warn tabular-nums>{{
            lacking.length
          }}</b>
        </button>
      </div>

      <div ref="area" md:(flex-1 min-h-0 overflow-auto) px-3 pb-2 data-item-scroll>
        <NeedsList v-if="tab === 'needs'" :lacking="lacking" :has-inventory="!!inventory" :unknown="unknown" bare />
        <ul
          v-else-if="items.length"
          grid
          gap-x-1.5
          gap-y-2
          class="grid-cols-[repeat(auto-fill,minmax(4.25rem,1fr))]"
          data-item-grid
        >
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
            <span block text-center text-xs text-muted break-words data-item-name>{{ itemName(x) }}</span>
          </li>
        </ul>
        <p v-else class="hint" data-items-empty>
          {{ records?.inventory ? t('這裡沒有道具。') : t('道具在角色下次上線後顯示。') }}
        </p>
      </div>
    </section>
  </main>
</template>
