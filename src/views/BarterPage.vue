<script setup lang="ts">
// The stock left in the barter shops the player follows: the products picked in the dialog, by shop, each with what
// can still be bought this cycle. The shops sit by area or in an order of the player's own (dragged, or moved by the
// arrows); what is followed and the order are kept by the app, the same on every device.
import { useIntervalFn, useMediaQuery } from '@vueuse/core'
import { storeToRefs } from 'pinia'
import { computed, onMounted, ref } from 'vue'
import BarterPicker from '@/components/barter/BarterPicker.vue'
import GameIcon from '@/components/barter/GameIcon.vue'
import Icon from '@/components/Icon.vue'
import Toggle from '@/components/ui/Toggle.vue'
import { byRegion, moveShop, needs, shopStock, sortShops, type BarterRow, type ShopStock } from '@/lib/barter'
import { t } from '@/lib/i18n'
import { until } from '@/lib/missions'
import { useTabSwipe } from '@/lib/tabSwipe'
import { useBarterStore } from '@/stores/barter'
import { useNamesStore } from '@/stores/names'
import { useProgressStore } from '@/stores/progress'

const store = useProgressStore()
const names = useNamesStore()
onMounted(() => void store.load())
const now = ref(Date.now() / 1000)
useIntervalFn(() => (now.value = Date.now() / 1000), 30_000)

const pick = ref<string | null>(null)
const chars = computed(() => store.progress.characters)
const char = computed(() => chars.value.find((c) => c.name === pick.value) ?? chars.value[0])

/** Product keys followed, the shops' order (keys), and how they are laid out. */
const { tracked, order, byArea, needOrder } = storeToRefs(useBarterStore())
const arranging = ref(false)
const adding = ref(false)

const stocks = computed<ShopStock[]>(() => {
  const c = char.value
  if (!c) return []
  const only = new Set(tracked.value)
  const list = names.names.barterShops
    .map((s) => shopStock(c, s, now.value, only, chars.value))
    .filter((x) => x.rows.length)
    .map((x) => ({ ...x, key: x.shop.key }))
  return sortShops(list, order.value)
})
const groups = computed(() =>
  byArea.value
    ? byRegion(stocks.value.map((x) => ({ ...x, region: x.shop.region, regionKey: x.shop.regionKey })))
    : [{ region: '', regionKey: '*', items: stocks.value.map((x) => ({ ...x, region: '', regionKey: '*' })) }],
)

/** What the products still to buy cost, against what the character holds (bag and storages). */
const inventory = computed(() => char.value?.records?.inventory ?? null)
const wanted = computed(() => needs(stocks.value, inventory.value))
/** The materials' own order (ids), kept on this device; what is not in it yet goes last, in the default order. */
const lacking = computed(() => {
  const at = (id: string) => {
    const i = needOrder.value.indexOf(id)
    return i < 0 ? Infinity : i
  }
  return wanted.value
    .filter((n) => n.missing !== null && n.missing > 0)
    .map((n, i) => ({ n, i }))
    .sort((a, b) => at(a.n.id) - at(b.n.id) || a.i - b.i)
    .map((x) => x.n)
})
/** Dragging a material by its handle (pointer events, so a finger does it too): it moves to where it is let go. */
const needDrag = ref<{ id: string; over: string } | null>(null)
function needDown(e: PointerEvent, id: string) {
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
  needDrag.value = { id, over: id }
}
function needMove(e: PointerEvent) {
  const d = needDrag.value
  if (!d) return
  const over = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-lack]')?.dataset.lack
  if (over) d.over = over
}
function needUp() {
  const d = needDrag.value
  needDrag.value = null
  if (!d || d.over === d.id) return
  const ids = lacking.value.map((n) => n.id)
  const from = ids.indexOf(d.id)
  const to = ids.indexOf(d.over)
  if (from < 0 || to < 0) return
  ids.splice(to, 0, ...ids.splice(from, 1))
  needOrder.value = ids.concat(needOrder.value.filter((k) => !ids.includes(k)))
}
/** Wide: the materials stand as a column at the end; narrow: the page has two tabs, shops and materials. */
const wide = useMediaQuery('(min-width: 768px)')
const tab = ref<'shops' | 'needs'>('shops')
const page = ref<HTMLElement | null>(null)
useTabSwipe(page, ['shops', 'needs'] as const, tab, () => !wide.value)
const unknown = computed(() => wanted.value.filter((n) => n.missing === null))

const open = computed(() => stocks.value.reduce((n, x) => n + x.rows.filter((r) => r.left > 0).length, 0))
const total = computed(() => stocks.value.reduce((n, x) => n + x.rows.length, 0))

/** As many columns as fit cards of at least 16rem, up to five (the gaps are 0.5rem). */
const COLUMNS = { gridTemplateColumns: 'repeat(auto-fill, minmax(max(16rem, calc((100% - 2rem) / 5)), 1fr))' }
/** Shops differ in height, so they flow down columns (up to four, each at least 16rem) and fill each other's gaps. */
const FLOW = { columns: '16rem 4', columnGap: '0.5rem' }

const title = (r: BarterRow) => (r.item || t('（名稱未知）')) + (r.amount > 1 ? ` ×${r.amount}` : '')
function hint(r: BarterRow) {
  const limit = !r.limit
    ? t('不限購')
    : r.scope === 'account'
      ? t('每個帳號限購 {n} 次', { n: r.limit })
      : t('每個角色限購 {n} 次', { n: r.limit })
  return [`${r.priceItem} ×${r.price}`, limit, r.conditional ? t('需符合購買條件') : ''].filter(Boolean).join('・')
}
const cycle = (x: ShopStock) => (x.shop.cycle === 'weekly' ? t('每週') : t('每日'))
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
      {{ t('還沒有角色資料：進遊戲後換一次區域（或傳送）就會出現。') }}
    </p>
    <template v-else>
      <div flex flex-wrap items-center gap-1.5>
        <button
          v-for="c in chars"
          :key="c.name"
          class="btn"
          :class="c.name === char.name ? 'border-accent text-accent' : ''"
          :aria-pressed="c.name === char.name"
          @click="pick = c.name"
        >
          {{ c.name }}
        </button>
      </div>

      <!-- Nothing followed yet: say what the page is for, and the way in. -->
      <div v-if="!stocks.length" flex-1 grid place-items-center data-empty>
        <div flex flex-col items-center gap-3 max-w-sm text-center px-4>
          <span size-16 grid place-items-center rounded-full bg-raised border border-line text-accent
            ><Icon name="shop" :size="32"
          /></span>
          <h2 text-base font-semibold>{{ t('商店庫存追蹤') }}</h2>
          <p class="hint" text-sm>{{ t('挑選要關注的商品，這裡就會列出每樣還能買幾次，以及多久後重置。') }}</p>
          <button type="button" class="btn-primary" data-add @click="adding = true">
            <Icon name="plus" />{{ t('新增追蹤') }}
          </button>
        </div>
      </div>

      <template v-else>
        <div flex flex-wrap items-center gap-2 data-tools>
          <span class="card-title" tabular-nums>{{ t('還能買') }} {{ open }}/{{ total }}</span>
          <label ml-auto flex items-center gap-2 text-xs text-muted cursor-pointer>
            {{ t('依地區') }}<Toggle v-model="byArea" :label="t('依地區')" />
          </label>
          <button
            type="button"
            class="btn"
            :aria-pressed="arranging"
            :class="arranging ? 'border-accent text-accent' : ''"
            data-arrange
            @click="arranging = !arranging"
          >
            <Icon name="grip" />{{ t('排序') }}
          </button>
          <button type="button" class="btn-primary" data-add @click="adding = true">
            <Icon name="plus" />{{ t('新增追蹤') }}
          </button>
        </div>

        <div v-if="!wide" flex gap-1.5 role="tablist" data-tabs>
          <button
            v-for="x in [
              { id: 'shops', label: t('商店') },
              { id: 'needs', label: t('缺少的材料') + (inventory ? ` ${lacking.length}` : '') },
            ] as const"
            :key="x.id"
            type="button"
            role="tab"
            class="btn"
            flex-1
            :class="tab === x.id ? 'border-accent text-accent' : ''"
            :aria-selected="tab === x.id"
            @click="tab = x.id"
          >
            {{ x.label }}
          </button>
        </div>

        <div flex gap-2 :class="wide ? 'flex-row flex-1 min-h-0' : 'flex-col'">
          <div v-show="wide || tab === 'shops'" flex flex-col gap-2 flex-1 min-w-0 :class="wide ? 'overflow-auto' : ''">
            <section v-for="g in groups" :key="g.regionKey" shrink-0 flex flex-col gap-1.5 data-group>
              <h2 v-if="byArea" flex items-center gap-2 text-sm font-semibold text-muted>
                <span size-6 grid place-items-center rounded-full bg-raised border border-line text-accent
                  ><Icon name="pin" :size="14"
                /></span>
                {{ g.region || t('其他') }}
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
                      <span block break-words class="hint"
                        >{{ x.shop.npc }}・{{ cycle(x)
                        }}<template v-if="x.reset"
                          >・{{ t('{time}後重置', { time: until(x.reset, now) }) }}</template
                        ></span
                      >
                    </div>
                    <template v-if="arranging">
                      <button
                        type="button"
                        class="btn-ghost"
                        p-1
                        disabled:opacity-30
                        :disabled="i === 0"
                        :aria-label="t('{name} 往上', { name: x.shop.name })"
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
                        :aria-label="t('{name} 往下', { name: x.shop.name })"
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
                          <span
                            v-if="r.scope === 'account'"
                            class="shrink-0 rounded-full border border-line bg-raised px-1.5 text-xs leading-4 text-muted"
                            data-account
                            >{{ t('帳號共用') }}</span
                          >
                        </span>
                        <span flex items-center gap-1 class="hint"
                          ><GameIcon kind="item" :name="r.priceIcon" :size="14" />{{ r.priceItem }} ×{{ r.price
                          }}<template v-if="r.conditional">・{{ t('有條件') }}</template></span
                        >
                      </span>
                      <span
                        shrink-0
                        tabular-nums
                        text-sm
                        font-semibold
                        :class="r.left === 0 ? 'text-muted' : 'text-accent'"
                        data-left
                        >{{ !r.limit ? t('不限') : r.left === 0 ? t('已買完') : `${r.left}/${r.limit}` }}</span
                      >
                      <button
                        type="button"
                        class="btn-ghost"
                        p-1
                        :aria-label="t('取消追蹤 {name}', { name: title(r) })"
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
          <!-- What the products still to buy cost, less what is held: the lacking ones, with how many. -->
          <section
            v-show="wide || tab === 'needs'"
            class="card"
            flex
            flex-col
            gap-1
            px-3
            py-2
            data-needs
            :class="wide ? 'w-72 shrink-0 overflow-auto' : 'shrink-0'"
          >
            <h2 class="card-title" flex items-center gap-2>
              {{ t('缺少的材料') }}
              <span v-if="inventory" tabular-nums :class="lacking.length ? 'text-warn' : 'text-accent'">{{
                lacking.length
              }}</span>
            </h2>
            <p v-if="!inventory" class="hint">{{ t('還沒有背包資料：這個角色換一次區域後就會出現。') }}</p>
            <p v-else-if="!lacking.length" class="hint">{{ t('材料都夠了') }}</p>
            <ul v-else flex flex-col gap-2>
              <li
                v-for="n in lacking"
                :key="n.id"
                flex
                items-center
                gap-2
                min-w-0
                :data-lack="n.id"
                :class="needDrag && needDrag.over === n.id && needDrag.id !== n.id ? 'outline-2 outline-accent/60' : ''"
              >
                <GameIcon kind="item" :name="n.icon" :size="32" />
                <span flex-1 min-w-0>
                  <span block break-words text-sm>{{ n.name }}</span>
                  <span block break-words class="hint"
                    >{{ t('需要 {n}', { n: n.need }) }}・{{ t('背包 {n}', { n: n.bag ?? 0 }) }}・{{
                      t('保管箱 {n}', { n: n.storage ?? 0 })
                    }}</span
                  >
                </span>
                <span shrink-0 tabular-nums text-sm font-semibold text-warn>{{
                  t('缺 {n}', { n: n.missing ?? 0 })
                }}</span>
                <span
                  v-if="arranging"
                  shrink-0
                  cursor-grab
                  touch-none
                  text-muted
                  :aria-label="t('拖曳排序')"
                  data-need-grip
                  data-no-swipe
                  @pointerdown="needDown($event, n.id)"
                  @pointermove="needMove"
                  @pointerup="needUp"
                  @pointercancel="needDrag = null"
                >
                  <Icon name="grip" />
                </span>
              </li>
            </ul>
            <p v-if="inventory && unknown.length" class="hint">
              {{ t('還不知道持有量：{names}', { names: unknown.map((n) => n.name).join('、') }) }}
            </p>
          </section>
        </div>
      </template>
    </template>
    <BarterPicker v-model:open="adding" v-model:tracked="tracked" :shops="names.names.barterShops" />
  </main>
</template>
