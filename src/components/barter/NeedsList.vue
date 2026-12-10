<script setup lang="ts">
// The materials the followed products still need, short of what is held: the lacking ones with how many. While
// arranging, each has a handle to drag it by (pointer events, so a finger does it too); the new order goes up as ids.
import { ref } from 'vue'
import GameIcon from '@/components/barter/GameIcon.vue'
import Icon from '@/components/Icon.vue'
import Toggle from '@/components/ui/Toggle.vue'
import type { Need } from '@/lib/barter'
import { t } from '@/lib/i18n'

/** An item to make: how many ways there are and which one is used. */
type Made = { ways: number; pick: number }

const props = defineProps<{
  /** The lacking ones, in order. */
  lacking: Need[]
  /** The character's bag and storages are known (without them nothing can be said to lack). */
  hasInventory: boolean
  /** Ones whose held amount is not known. */
  unknown: Need[]
  arranging?: boolean
  /** Without its title (a tab already names it): the row is then only the switch, at the end. */
  bare?: boolean
  /** The game data has recipes to take the materials apart with. */
  canExpand?: boolean
  /** The items to make when taken apart, by key (empty when not): their rows are tagged. */
  made?: Map<number, Made>
}>()
/** Taken apart: the switch (on: the materials are shown as base ones). */
const expanding = defineModel<boolean>('expanding', { default: false })
/** The item to make that `n` is (when taken apart), if it is one. */
const craftOf = (n: Need): Made | undefined => (n.kind === 'item' ? props.made?.get(n.key) : undefined)
const emit = defineEmits<{ reorder: [ids: string[]]; nextRecipe: [key: number] }>()

const drag = ref<{ id: string; over: string } | null>(null)
function down(e: PointerEvent, id: string) {
  ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
  drag.value = { id, over: id }
}
function move(e: PointerEvent) {
  const d = drag.value
  if (!d) return
  const over = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-lack]')?.dataset.lack
  if (over) d.over = over
}
function up() {
  const d = drag.value
  drag.value = null
  if (!d || d.over === d.id) return
  const ids = props.lacking.map((n) => n.id)
  const from = ids.indexOf(d.id)
  const to = ids.indexOf(d.over)
  if (from < 0 || to < 0) return
  ids.splice(to, 0, ...ids.splice(from, 1))
  emit('reorder', ids)
}
</script>

<template>
  <!-- What the products still to buy cost, less what is held: the lacking ones, with how many. -->
  <section class="card px-3 py-2" flex flex-col gap-1 data-needs>
    <div flex items-center gap-2 data-needs-head>
      <h2 v-if="!bare" class="card-title" flex items-center gap-2>
        {{ t('barter.missingMaterials') }}
        <span v-if="hasInventory" tabular-nums :class="lacking.length ? 'text-warn' : 'text-accent'">{{
          lacking.length
        }}</span>
      </h2>
      <label v-if="canExpand && hasInventory" ml-auto flex items-center gap-2 text-sm data-needs-expand>
        <Toggle v-model="expanding" :label="t('barter.breakDownIntoBase')" />
        {{ t('barter.breakDownIntoBase') }}
      </label>
    </div>
    <p v-if="!hasInventory" class="hint">{{ t('barter.noBagData') }}</p>
    <p v-else-if="!lacking.length" class="hint">{{ t('barter.enough') }}</p>
    <ul v-else flex flex-col gap-2>
      <li
        v-for="n in lacking"
        :key="n.id"
        flex
        items-center
        gap-2
        min-w-0
        :data-lack="n.id"
        :class="drag && drag.over === n.id && drag.id !== n.id ? 'outline-2 outline-accent/60' : ''"
      >
        <GameIcon kind="item" :name="n.icon" :size="32" />
        <span flex-1 min-w-0>
          <span block break-words text-sm
            >{{ t('common.countOf', { name: n.name, n: n.need }) }}
            <button
              v-if="(craftOf(n)?.ways ?? 0) > 1"
              type="button"
              class="hint tag"
              :title="t('barter.otherRecipe')"
              data-need-craft
              @click="emit('nextRecipe', n.key)"
            >
              {{ t('barter.craft') }} {{ craftOf(n)!.pick + 1 }}/{{ craftOf(n)!.ways }}
            </button>
            <span v-else-if="craftOf(n)" class="hint tag" data-need-craft>{{ t('barter.craft') }}</span>
          </span>
          <span block break-words class="hint"
            >{{ t('barter.bag', { n: n.bag ?? 0 }) }}{{ t('common.sep')
            }}{{ t('barter.storage', { n: n.storage ?? 0 }) }}</span
          >
        </span>
        <span shrink-0 tabular-nums text-sm font-semibold text-warn>{{
          t('barter.short', { n: n.missing ?? 0 })
        }}</span>
        <span
          v-if="arranging"
          shrink-0
          cursor-grab
          touch-none
          text-muted
          :aria-label="t('barter.dragReorder')"
          data-need-grip
          data-no-swipe
          @pointerdown="down($event, n.id)"
          @pointermove="move"
          @pointerup="up"
          @pointercancel="drag = null"
        >
          <Icon name="grip" />
        </span>
      </li>
    </ul>
    <p v-if="hasInventory && unknown.length" class="hint">
      {{ t('barter.holdingUnknown', { names: unknown.map((n) => n.name).join(t('common.listSeparator')) }) }}
    </p>
  </section>
</template>

<style scoped>
/* The tag beside an item to make: one line, so the row is as tall as the others. */
.tag {
  margin-left: 0.25rem;
  padding: 0 0.25rem;
  border: 1px solid currentColor;
  border-radius: 0.25rem;
  font-size: 0.75rem;
  white-space: nowrap;
}
</style>
