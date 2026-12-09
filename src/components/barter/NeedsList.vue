<script setup lang="ts">
// The materials the followed products still need, short of what is held: the lacking ones with how many. While
// arranging, each has a handle to drag it by (pointer events, so a finger does it too); the new order goes up as ids.
import { ref } from 'vue'
import GameIcon from '@/components/barter/GameIcon.vue'
import Icon from '@/components/Icon.vue'
import type { Need } from '@/lib/barter'
import { t } from '@/lib/i18n'

const props = defineProps<{
  /** The lacking ones, in order. */
  lacking: Need[]
  /** The character's bag and storages are known (without them nothing can be said to lack). */
  hasInventory: boolean
  /** Ones whose held amount is not known. */
  unknown: Need[]
  arranging?: boolean
  /** Without its own card and title (a tab already names it). */
  bare?: boolean
}>()
const emit = defineEmits<{ reorder: [ids: string[]] }>()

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
  <section :class="bare ? undefined : 'card px-3 py-2'" flex flex-col gap-1 data-needs>
    <h2 v-if="!bare" class="card-title" flex items-center gap-2>
      {{ t('缺少的材料') }}
      <span v-if="hasInventory" tabular-nums :class="lacking.length ? 'text-warn' : 'text-accent'">{{
        lacking.length
      }}</span>
    </h2>
    <p v-if="!hasInventory" class="hint">{{ t('還沒有背包資料，換區域或傳送後出現。') }}</p>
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
        :class="drag && drag.over === n.id && drag.id !== n.id ? 'outline-2 outline-accent/60' : ''"
      >
        <GameIcon kind="item" :name="n.icon" :size="32" />
        <span flex-1 min-w-0>
          <span block break-words text-sm>{{ n.name }} ×{{ n.need }}</span>
          <span block break-words class="hint"
            >{{ t('背包 {n}', { n: n.bag ?? 0 }) }}・{{ t('保管箱 {n}', { n: n.storage ?? 0 }) }}</span
          >
        </span>
        <span shrink-0 tabular-nums text-sm font-semibold text-warn>{{ t('缺 {n}', { n: n.missing ?? 0 }) }}</span>
        <span
          v-if="arranging"
          shrink-0
          cursor-grab
          touch-none
          text-muted
          :aria-label="t('拖曳排序')"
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
      {{ t('還不知道持有量：{names}', { names: unknown.map((n) => n.name).join('、') }) }}
    </p>
  </section>
</template>
