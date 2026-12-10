<script setup lang="ts">
// The stock left in the barter shops the player follows: the products picked in the dialog, by shop, each with what
// can still be bought this cycle. The shops sit by area or in an order of the player's own (dragged, or moved by the
// arrows); what is followed and the order are kept by the app, the same on every device.
import { useIntervalFn, useMediaQuery } from '@vueuse/core'
import { storeToRefs } from 'pinia'
import { computed, onMounted, ref } from 'vue'
import BarterPicker from '@/components/barter/BarterPicker.vue'
import GameIcon from '@/components/barter/GameIcon.vue'
import NeedsList from '@/components/barter/NeedsList.vue'
import Icon from '@/components/Icon.vue'
import LabelSwitch from '@/components/LabelSwitch.vue'
import Tag from '@/components/ui/Tag.vue'
import { byRegion, moveRegion, moveShop, type BarterRow, type ShopStock } from '@/lib/barter'
import { useBarterNeeds } from '@/lib/barterNeeds'
import { t } from '@/lib/i18n'
import { until } from '@/lib/missions'
import { useTabSwipe } from '@/lib/tabSwipe'
import { useBarterStore } from '@/stores/barter'
import { useNamesStore } from '@/stores/names'
import { useProgressStore } from '@/stores/progress'
import CharacterPicker from '@/components/CharacterPicker.vue'
import { usePickedCharacter } from '@/lib/pickedCharacter'

const store = useProgressStore()
const names = useNamesStore()
onMounted(() => void store.load())
const now = ref(Date.now() / 1000)
useIntervalFn(() => (now.value = Date.now() / 1000), 30_000)

const chars = computed(() => store.progress.characters)
const { pick, char } = usePickedCharacter(chars)

/** Product keys followed, the shops' order (keys), and how they are laid out. */
const { tracked, order, byArea } = storeToRefs(useBarterStore())
const arranging = ref(false)
const adding = ref(false)

/** The shops followed, with their stock, and the materials still to buy (shared with the items page). */
const { stocks, inventory, lacking, unknown, reorder, expanding, made, nextRecipe, canExpand } = useBarterNeeds(char)

const groups = computed(() =>
  byArea.value
    ? byRegion(stocks.value.map((x) => ({ ...x, region: x.shop.region, regionKey: x.shop.regionKey })))
    : [{ region: '', regionKey: '*', items: stocks.value.map((x) => ({ ...x, region: '', regionKey: '*' })) }],
)

/** Wide: the materials stand as a column at the end; narrow: the page has two tabs, shops and materials. */
const wide = useMediaQuery('(min-width: 768px)')
const tab = ref<'shops' | 'needs'>('shops')
const page = ref<HTMLElement | null>(null)
useTabSwipe(page, ['shops', 'needs'] as const, tab, () => !wide.value)

/** Shops differ in height, so they flow down columns (up to three, each at least 16rem: with the materials' column, four in all) and fill each other's gaps. */
const FLOW = { columns: '16rem 3', columnGap: '0.5rem' }

const title = (r: BarterRow) =>
  r.amount > 1 ? t('common.countOf', { name: r.item || t('common.nameUnknown'), n: r.amount }) : r.item || t('common.nameUnknown')
function hint(r: BarterRow) {
  const limit = !r.limit
    ? t('barter.noLimit')
    : r.scope === 'account'
      ? t('barter.limitPerAccount', { n: r.limit })
      : t('barter.limitPerCharacter', { n: r.limit })
  return [t('common.countOf', { name: r.priceItem, n: r.price }), limit, r.conditional ? t('barter.conditionNote') : ''].filter(Boolean).join(t('common.sep'))
}
const cycle = (x: ShopStock) => (x.shop.cycle === 'weekly' ? t('common.weekly') : t('common.daily'))
const untrack = (key: number) => (tracked.value = tracked.value.filter((k) => k !== key))

// Moving a shop: dragged, or by the arrows (a finger cannot drag a row of a list that scrolls).
const drag = ref<{ key: number; over: number | null } | null>(null)
function move(shown: number[], key: number, before: number | null) {
  order.value = moveShop(
    stocks.value.map((x) => x.shop.key).concat(order.value.filter((k) => !stocks.value.some((x) => x.shop.key === k))),
    shown,
    key,
    before,
  )
}
/** Areas with a name (the shops of none stay last). */
const placed = computed(() => groups.value.filter((g) => g.regionKey).length)
function stepRegion(i: number, by: -1 | 1) {
  order.value = moveRegion(
    order.value,
    groups.value.map((g) => g.items.map((x) => x.shop.key)),
    i,
    by,
  )
}
function drop(shown: number[]) {
  const d = drag.value
  drag.value = null
  if (d && d.over !== null && d.over !== d.key) move(shown, d.key, d.over)
}
function step(shown: number[], i: number, by: -1 | 1) {
  const at = i + by
  if (at < 0 || at >= shown.length) return
  move(shown, shown[i]!, by < 0 ? shown[at]! : (shown[at + 1] ?? null))
}
</script>

<template>
  <main ref="page" class="page" min-h-0 overflow-auto p-2 flex flex-col gap-2>
    <p v-if="!char" class="empty" h-full grid place-items-center text-center>
      {{ t('common.noCharacterData') }}
    </p>
    <template v-else>
      <CharacterPicker :chars="chars" :picked="char.id" @pick="pick = $event" />

      <!-- Nothing followed yet: say what the page is for, and the way in. -->
      <div v-if="!stocks.length" flex-1 grid place-items-center data-empty>
        <div flex flex-col items-center gap-3 max-w-sm text-center px-4>
          <span size-16 grid place-items-center rounded-full bg-raised border border-line text-accent
            ><Icon name="shop" :size="32"
          /></span>
          <h2 text-base font-semibold>{{ t('common.shopStock') }}</h2>
          <p class="hint" text-sm>{{ t('barter.emptyHint') }}</p>
          <button type="button" class="btn-primary" data-add @click="adding = true">
            <Icon name="plus" />{{ t('barter.addTracking') }}
          </button>
        </div>
      </div>

      <template v-else>
        <!-- The page's controls sit in the header (<TopBar>'s #topbar-meta, at the right). -->
        <Teleport defer to="#topbar-meta">
          <div flex items-center gap-2 data-tools>
            <LabelSwitch
              v-model="byArea"
              :off-text="t('barter.free')"
              :on-text="t('barter.area')"
              :label="t('barter.layout')"
              :title="t('barter.layoutChoice')"
            />
            <button
              type="button"
              class="btn"
              :aria-pressed="arranging"
              :class="arranging ? 'border-accent text-accent' : ''"
              data-arrange
              @click="arranging = !arranging"
            >
              <Icon name="grip" />{{ t('barter.reorder') }}
            </button>
            <button type="button" class="btn-primary" data-add :aria-label="t('barter.addTracking')" @click="adding = true">
              <Icon name="plus" /><span max-sm:hidden>{{ t('barter.addTracking') }}</span>
            </button>
          </div>
        </Teleport>

        <div v-if="!wide" class="tab-bar bleed-page" shrink-0 role="tablist" data-tabs>
          <button
            v-for="x in [
              { id: 'shops', label: t('barter.shops') },
              { id: 'needs', label: t('barter.missingMaterials') + (inventory ? ` ${lacking.length}` : '') },
            ] as const"
            :key="x.id"
            type="button"
            role="tab"
            class="tab-item"
            :aria-selected="tab === x.id"
            @click="tab = x.id"
          >
            {{ x.label }}
          </button>
        </div>

        <div flex gap-2 :class="wide ? 'flex-row flex-1 min-h-0' : 'flex-col'">
          <div v-show="wide || tab === 'shops'" flex flex-col gap-2 flex-1 min-w-0 :class="wide ? 'overflow-auto' : ''">
            <section v-for="(g, gi) in groups" :key="g.regionKey" shrink-0 flex flex-col gap-1.5 data-group>
              <h2 v-if="byArea" flex items-center gap-2 text-sm font-semibold text-muted>
                <span size-6 grid place-items-center rounded-full bg-raised border border-line text-accent
                  ><Icon name="pin" :size="14"
                /></span>
                <span flex-1 min-w-0 break-words>{{ g.region || t('common.other') }}</span>
                <template v-if="arranging && g.regionKey">
                  <button
                    type="button"
                    class="btn-ghost"
                    p-1
                    disabled:opacity-30
                    :disabled="gi === 0"
                    :aria-label="t('common.moveUp', { name: g.region })"
                    data-region-up
                    @click="stepRegion(gi, -1)"
                  >
                    <Icon name="chevron" class="rotate-180" />
                  </button>
                  <button
                    type="button"
                    class="btn-ghost"
                    p-1
                    disabled:opacity-30
                    :disabled="gi >= placed - 1"
                    :aria-label="t('common.moveDown', { name: g.region })"
                    data-region-down
                    @click="stepRegion(gi, 1)"
                  >
                    <Icon name="chevron" />
                  </button>
                </template>
              </h2>
              <ul :style="FLOW" @dragover.prevent @drop.prevent="drop(g.items.map((x) => x.shop.key))">
                <li
                  v-for="(x, i) in g.items"
                  :key="x.shop.key"
                  class="card"
                  flex
                  flex-col
                  min-w-0
                  mb-2
                  break-inside-avoid
                  :draggable="arranging"
                  :class="{
                    'outline-2 outline-accent/60': drag && drag.over === x.shop.key && drag.key !== x.shop.key,
                    'cursor-grab': arranging,
                  }"
                  data-shop
                  @dragstart="drag = { key: x.shop.key, over: x.shop.key }"
                  @dragenter="drag && (drag.over = x.shop.key)"
                  @dragend="drag = null"
                >
                  <header flex items-center gap-2 px-3 pt-2 pb-1>
                    <GameIcon kind="npc" :name="x.shop.npcIcon" :size="36" round />
                    <div flex-1 min-w-0>
                      <b block break-words text-sm>{{ x.shop.name }}</b>
                      <span flex flex-wrap items-center gap-x-1.5 class="hint"
                        ><span break-words min-w-0>{{ x.shop.npc }}</span
                        ><Tag>{{ cycle(x) }}</Tag></span
                      >
                    </div>
                    <span v-if="x.reset" shrink-0 tabular-nums whitespace-nowrap class="hint" data-reset>{{
                      until(x.reset, now)
                    }}</span>
                    <template v-if="arranging">
                      <button
                        type="button"
                        class="btn-ghost"
                        p-1
                        disabled:opacity-30
                        :disabled="i === 0"
                        :aria-label="t('common.moveUp', { name: x.shop.name })"
                        @click="
                          step(
                            g.items.map((y) => y.shop.key),
                            i,
                            -1,
                          )
                        "
                      >
                        <Icon name="chevron" class="rotate-180" />
                      </button>
                      <button
                        type="button"
                        class="btn-ghost"
                        p-1
                        disabled:opacity-30
                        :disabled="i === g.items.length - 1"
                        :aria-label="t('common.moveDown', { name: x.shop.name })"
                        @click="
                          step(
                            g.items.map((y) => y.shop.key),
                            i,
                            1,
                          )
                        "
                      >
                        <Icon name="chevron" />
                      </button>
                      <Icon name="grip" text-muted />
                    </template>
                  </header>
                  <ul flex flex-col px-2 pb-2>
                    <li
                      v-for="r in x.rows"
                      :key="r.key"
                      flex
                      items-center
                      gap-2
                      px-1
                      py-1
                      rounded-lg
                      :class="r.left === 0 ? 'opacity-50' : ''"
                      :title="hint(r)"
                      data-barter
                    >
                      <GameIcon kind="item" :name="r.itemIcon" :size="32" />
                      <span flex-1 min-w-0>
                        <span flex flex-wrap items-center gap-x-1.5 min-w-0 text-sm>
                          <span break-words min-w-0>{{ title(r) }}</span>
                          <Tag v-if="r.scope === 'account'" data-account>{{ t('common.accountWide') }}</Tag>
                          <Tag v-if="r.conditional">{{ t('barter.condition') }}</Tag>
                        </span>
                        <span flex items-center gap-1 class="hint"
                          ><GameIcon kind="item" :name="r.priceIcon" :size="14" />{{ t('common.countOf', { name: r.priceItem, n: r.price }) }}</span
                        >
                      </span>
                      <span
                        shrink-0
                        tabular-nums
                        text-sm
                        font-semibold
                        :class="r.left === 0 ? 'text-muted' : 'text-accent'"
                        data-left
                        >{{
                          !r.limit
                            ? t('barter.unlimited')
                            : r.left === null
                              ? t('barter.leftUnknown', { limit: r.limit })
                              : r.left === 0
                                ? t('barter.soldOut')
                                : `${r.left}/${r.limit}`
                        }}</span
                      >
                      <button
                        type="button"
                        class="btn-ghost"
                        p-1
                        :aria-label="t('barter.untrack', { name: title(r) })"
                        @click="untrack(r.key)"
                      >
                        <Icon name="close" :size="14" />
                      </button>
                    </li>
                  </ul>
                </li>
              </ul>
            </section>
          </div>
          <NeedsList
            v-show="wide || tab === 'needs'"
            :bare="!wide"
            :lacking="lacking"
            :has-inventory="!!inventory"
            :unknown="unknown"
            v-model:expanding="expanding"
            :made="made"
            :can-expand="canExpand"
            @next-recipe="nextRecipe"
            :arranging="arranging"
            :class="wide ? 'w-72 shrink-0 overflow-auto' : 'shrink-0'"
            @reorder="reorder"
          />
        </div>
      </template>
    </template>
    <BarterPicker v-model:open="adding" v-model:tracked="tracked" :shops="names.names.barterShops" />
  </main>
</template>
