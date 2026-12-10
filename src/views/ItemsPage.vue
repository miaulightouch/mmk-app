<script setup lang="ts">
// What the character carries, as last told: the bag and the two storages (a tab each, with how full the one shown is),
// and what is in each, the game's way (the icon with its count, the name under it). The page keeps its own height: the tabs stay where they are and the items scroll.
import { computed, ref } from 'vue'
import DyeUnknownMark from '@/components/character/DyeUnknownMark.vue'
import { iconUrl } from '@/lib/backend'
import { type Place, heldItems, known, loadShare, loadText } from '@/lib/character'
import { useCurrentCharacter } from '@/lib/currentCharacter'
import { N, t, type Key } from '@/lib/i18n'
import { questText } from '@/lib/quests'
import { tileStyle } from '@/lib/rarity'
import { useNamesStore } from '@/stores/names'

const names = useNamesStore()
const { c, records } = useCurrentCharacter()

/** Icons the app could not give (the client has none): the item's name stands in; not asked for twice. */
const broken = ref(new Set<string>())
const itemIcon = (x: { icon: string; rune: boolean }) => {
  const url = names.iconsReady && x.icon ? iconUrl(x.rune ? 'rune' : 'item', x.icon) : undefined
  return url && !broken.value.has(url) ? url : undefined
}
const failed = (url: string | undefined) => {
  if (url) broken.value = new Set(broken.value).add(url)
}

const tab = ref<Place>('bag')
const TABS: { key: Place; text: Key }[] = [
  { key: 'bag', text: N('common.bag') },
  { key: 'accountStorage', text: N('items.accountStorage') },
  { key: 'characterStorage', text: N('items.characterStorage') },
]
const items = computed(() => heldItems(records.value?.inventory, tab.value, names.names.items ?? {}))
/** As the game shows it: a name can hold the game's markers (a rune's tier). */
const shown = (x: string) => questText(x, names.names.npcs, names.names.questWords ?? {})
const itemName = (x: { key: number; name: string }) => shown(x.name) || t('items.itemLabel', { key: x.key })

/** How full the place shown is (the character's bag and storages as last told; none told: not shown). */
const load = computed(() => {
  const l = c.value?.[tab.value]
  const text = loadText(l)
  return l && text ? { text, share: loadShare(l), weightKnown: l.weight != null } : null
})
const barTone = (s: number | null) =>
  s == null ? 'bg-muted' : s >= 0.9 ? 'bg-bad' : s >= 0.7 ? 'bg-warn' : 'bg-accent'
</script>

<template>
  <main class="page" min-h-0 p-2 flex flex-col gap-1.5>
    <p v-if="!known(c)" class="hint" grid place-items-center text-center h-full p-4 data-empty>
      {{ t('common.noCharacterData') }}
    </p>

    <template v-else>
      <!-- The tabs stay at the top while the items scroll. -->
      <div class="tab-bar bleed-page" shrink-0 role="tablist" data-places>
        <button
          v-for="p in TABS"
          :key="p.key"
          type="button"
          role="tab"
          class="tab-item max-sm:!px-1.5"
          :aria-selected="tab === p.key"
          :data-place="p.key"
          @click="tab = p.key"
        >
          {{ t(p.text) }}
          <!-- A phone has no room for a row of its own: how heavy the place shown is goes in its tab. -->
          <small v-if="tab === p.key && load" ml-1 text-xs text-muted tabular-nums sm:hidden data-tab-load>{{
            load.text.replace(/ /g, '')
          }}</small>
        </button>
      </div>

      <section class="card" flex flex-col flex-1 min-w-0 min-h-0 data-items>
        <!-- How full the place shown is: what it holds / what it can. -->
        <div v-if="load" max-sm:hidden flex items-center gap-2 px-3 pt-2 pb-1 text-sm data-load :data-load-place="tab">
          <span class="hint">{{ t('items.weight') }}</span>
          <span tabular-nums data-load-text :data-load-weight="load.weightKnown ? 'known' : 'unknown'">{{ load.text }}</span>
          <div flex-1 h-1.5 rounded-full bg-bg overflow-hidden min-w-8>
            <div h-full rounded-full :class="barTone(load.share)" :style="{ width: `${(load.share ?? 0) * 100}%` }" />
          </div>
        </div>

        <div flex-1 min-h-0 overflow-auto px-3 py-2 data-item-scroll>
          <ul
            v-if="items.length"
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
              :title="t('common.countOf', { name: itemName(x), n: x.count.toLocaleString() })"
              data-item
              :data-key="x.key"
            >
              <span
                relative
                aspect-square
                rounded-md
                border
                grid
                place-items-center
                overflow-hidden
                :style="tileStyle(x.rarity)"
                data-tile
                :data-rarity="x.rarity"
              >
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
                <DyeUnknownMark v-if="itemIcon(x) && names.dyeUnknown.has(x.icon)" />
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
            {{ records?.inventory ? t('items.empty') : t('items.afterLogin') }}
          </p>
        </div>
      </section>
    </template>
  </main>
</template>
