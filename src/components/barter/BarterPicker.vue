<script setup lang="ts">
// The dialog to pick what to follow: the shops by area, each area and shop folding, a search over items, shops, their
// merchants and areas. Every line starts with a picture: the merchant's portrait, the item's icon, and for an area a
// pin (the game has no picture for an area).
import { computed, ref } from 'vue'
import GameIcon from '@/components/barter/GameIcon.vue'
import Icon from '@/components/Icon.vue'
import Modal from '@/components/ui/Modal.vue'
import Tag from '@/components/ui/Tag.vue'
import { byRegion } from '@/lib/barter'
import { t } from '@/lib/i18n'
import type { BarterProduct, BarterShop } from '@/types'

const open = defineModel<boolean>('open', { required: true })
const tracked = defineModel<number[]>('tracked', { required: true })
const props = defineProps<{ shops: BarterShop[] }>()

const query = ref('')
const folded = ref(new Set<string>())
/** Shops are folded until opened; areas are open until folded. */
const unfolded = ref(new Set<number>())
const searching = computed(() => query.value.trim() !== '')

const norm = (s: string) => s.trim().toLowerCase()
const has = (s: string, q: string) => norm(s).includes(q)

type View = { shop: BarterShop; products: BarterProduct[] }
/** The shops with what shows of each: all of it where the search names the shop, its merchant or its area, else only
    the products that it names. */
const views = computed<View[]>(() => {
  const q = norm(query.value)
  const now = Date.now() / 1000
  const onSale = (p: BarterProduct) => !(p.start > 0 && p.start > now) && !(p.end > 0 && p.end <= now)
  return props.shops
    .map((s) => ({ ...s, products: s.products.filter(onSale) }))
    .flatMap((shop) => {
      if (!q) return [{ shop, products: shop.products }]
      if (has(shop.name, q) || has(shop.npc, q) || has(shop.region, q)) return [{ shop, products: shop.products }]
      const products = shop.products.filter((p) => has(p.item, q) || has(p.priceItem, q))
      return products.length ? [{ shop, products }] : []
    })
})
const regions = computed(() =>
  byRegion(views.value.map((v) => ({ ...v, region: v.shop.region, regionKey: v.shop.regionKey }))),
)

const tick = computed(() => new Set(tracked.value))
/** How much of the whole shop is followed (not only what the search shows): all, some or none. */
const state = (v: View) => {
  const n = v.shop.products.filter((p) => tick.value.has(p.key)).length
  return n === 0 ? 'none' : n === v.shop.products.length ? 'all' : 'some'
}
/** `text` in parts, those the search names marked. */
function parts(text: string): { text: string; hit: boolean }[] {
  const q = norm(query.value)
  const at = q ? text.toLowerCase().indexOf(q) : -1
  if (at < 0) return [{ text, hit: false }]
  return [
    { text: text.slice(0, at), hit: false },
    { text: text.slice(at, at + q.length), hit: true },
    { text: text.slice(at + q.length), hit: false },
  ].filter((x) => x.text)
}
const count = (v: View) => v.shop.products.filter((p) => tick.value.has(p.key)).length

function toggle(key: number) {
  tracked.value = tick.value.has(key) ? tracked.value.filter((k) => k !== key) : [...tracked.value, key]
}
function toggleShop(v: View) {
  const keys = v.products.map((p) => p.key)
  const all = keys.every((k) => tick.value.has(k))
  tracked.value = all
    ? tracked.value.filter((k) => !keys.includes(k))
    : [...tracked.value, ...keys.filter((k) => !tick.value.has(k))]
}
function flipRegion(k: string) {
  const s = new Set(folded.value)
  if (!s.delete(k)) s.add(k)
  folded.value = s
}
function flipShop(k: number) {
  const s = new Set(unfolded.value)
  if (!s.delete(k)) s.add(k)
  unfolded.value = s
}
const shopOpen = (v: View) => searching.value || unfolded.value.has(v.shop.key)
const regionOpen = (k: string) => searching.value || !folded.value.has(k)
const cycle = (s: BarterShop) => (s.cycle === 'weekly' ? t('common.weekly') : t('common.daily'))
const title = (p: BarterProduct) =>
  p.amount > 1 ? t('common.countOf', { name: p.item || t('common.nameUnknown'), n: p.amount }) : p.item || t('common.nameUnknown')
</script>

<template>
  <Modal v-model:open="open" :title="t('barter.addTracking')" :description="t('barter.pickProducts')">
    <label relative flex items-center>
      <Icon name="search" text-muted absolute left-2.5 pointer-events-none />
      <input
        v-model="query"
        type="search"
        class="field"
        w-full
        pl-8
        :placeholder="t('barter.searchPlaceholder')"
        data-search
      />
    </label>
    <div flex flex-col gap-1 overflow-y-auto class="h-[60vh] max-sm:h-[65vh]" min-h-0 pr-1 data-picker>
      <p v-if="!regions.length" class="empty">{{ t('barter.noMatches') }}</p>
      <section v-for="g in regions" :key="g.regionKey" data-region>
        <button
          type="button"
          flex
          w-full
          items-center
          gap-2
          px-1
          py-1.5
          rounded-lg
          text-left
          cursor-pointer
          hover:bg-raised
          :aria-expanded="regionOpen(g.regionKey)"
          @click="flipRegion(g.regionKey)"
        >
          <span size-8 shrink-0 grid place-items-center rounded-full bg-raised border border-line text-accent
            ><Icon name="pin" :size="18"
          /></span>
          <b flex-1 min-w-0 truncate>{{ g.region || t('common.other') }}</b>
          <span class="hint" tabular-nums>{{ g.items.length }}</span>
          <Icon name="chevron" text-muted :class="regionOpen(g.regionKey) ? '' : '-rotate-90'" />
        </button>
        <div v-if="regionOpen(g.regionKey)" flex flex-col gap-0.5 ml-4 pl-2 border-l border-line>
          <div v-for="v in g.items" :key="v.shop.key" data-shop>
            <div flex items-center gap-1>
              <button
                type="button"
                flex
                flex-1
                min-w-0
                items-center
                gap-2
                px-1
                py-1
                rounded-lg
                text-left
                cursor-pointer
                hover:bg-raised
                :aria-expanded="shopOpen(v)"
                @click="flipShop(v.shop.key)"
              >
                <GameIcon kind="npc" :name="v.shop.npcIcon" :size="32" round />
                <span flex-1 min-w-0>
                  <span block break-words text-sm>{{ v.shop.name }}</span>
                  <span flex flex-wrap items-center gap-x-1.5 class="hint"
                    ><span break-words min-w-0>{{ v.shop.npc }}</span
                    ><Tag>{{ cycle(v.shop) }}</Tag></span
                  >
                </span>
                <span v-if="count(v)" text-xs text-accent tabular-nums
                  >{{ count(v) }}/{{ v.shop.products.length }}</span
                >
                <Icon name="chevron" text-muted :class="shopOpen(v) ? '' : '-rotate-90'" />
              </button>
              <button
                type="button"
                class="btn-icon"
                :class="
                  state(v) === 'all'
                    ? 'border-accent bg-accent text-on-accent hover:bg-accent-hover'
                    : state(v) === 'some'
                      ? 'border-accent text-accent'
                      : 'text-muted'
                "
                :title="t('barter.selectAllOrNone')"
                :aria-label="t('barter.selectAllOrNone')"
                :aria-pressed="state(v) === 'some' ? 'mixed' : state(v) === 'all'"
                :data-state="state(v)"
                @click="toggleShop(v)"
              >
                <Icon :name="state(v) === 'none' ? 'plus' : 'check'" />
              </button>
            </div>
            <ul v-if="shopOpen(v)" flex flex-col ml-4 pl-2 border-l border-line>
              <li v-for="p in v.products" :key="p.key">
                <button
                  type="button"
                  flex
                  w-full
                  items-center
                  gap-2
                  px-1
                  py-1
                  rounded-lg
                  text-left
                  cursor-pointer
                  hover:bg-raised
                  role="checkbox"
                  :aria-checked="tick.has(p.key)"
                  data-product
                  @click="toggle(p.key)"
                >
                  <GameIcon kind="item" :name="p.itemIcon" :size="32" />
                  <span flex-1 min-w-0>
                    <span flex flex-wrap items-center gap-x-1.5 min-w-0 text-sm
                      ><span break-words min-w-0
                        ><template v-for="(x, i) in parts(title(p))" :key="i"
                          ><mark v-if="x.hit" class="bg-accent/90 text-on-accent rounded-sm px-0.5">{{ x.text }}</mark
                          ><template v-else>{{ x.text }}</template></template
                        ></span
                      ><Tag v-if="p.scope === 'account'">{{ t('common.accountWide') }}</Tag></span
                    >
                    <span flex items-center gap-1 class="hint"
                      ><GameIcon kind="item" :name="p.priceIcon" :size="14" /><span
                        ><template v-for="(x, i) in parts(p.priceItem)" :key="i"
                          ><mark v-if="x.hit" class="bg-accent/90 text-on-accent rounded-sm px-0.5">{{ x.text }}</mark
                          ><template v-else>{{ x.text }}</template></template
                        >
                        {{ t('common.times', { n: p.price }) }}</span
                      ></span
                    >
                  </span>
                  <span
                    size-5
                    shrink-0
                    grid
                    place-items-center
                    rounded
                    border
                    :class="tick.has(p.key) ? 'bg-accent border-accent text-on-accent' : 'border-line-strong'"
                    ><Icon v-if="tick.has(p.key)" name="check" :size="14"
                  /></span>
                </button>
              </li>
            </ul>
          </div>
        </div>
      </section>
    </div>
    <template #actions>
      <span class="hint" mr-auto self-center>{{ t('barter.trackedCount', { n: tracked.length }) }}</span>
      <button type="button" class="btn-primary" @click="open = false">{{ t('common.done') }}</button>
    </template>
  </Modal>
</template>
