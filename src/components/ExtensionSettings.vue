<script setup lang="ts">
// The settings' extension list: each extension with its switch and hooks, and the order the preprocessors and
// middleware run in (dragged, or moved with the arrows), across extensions.
import { computed, ref } from 'vue'
import { api } from '@/lib/backend'
import Icon from '@/components/Icon.vue'
import Toggle from '@/components/ui/Toggle.vue'
import { chain, moved } from '@/lib/extensionOrder'
import { extText, type ExtensionInfo, type HookKind, type HookOrder } from '@/lib/extensions'
import { host, N, t, type Key } from '@/lib/i18n'

const props = defineProps<{ list: ExtensionInfo[] }>()
const emit = defineEmits<{ removed: [id: string] }>()
/** Ids turned off. */
const off = defineModel<string[]>('off', { required: true })
const order = defineModel<HookOrder>('order', { required: true })

const KINDS: { kind: Exclude<HookKind, 'listen'>; title: Key; hint: Key }[] = [
  { kind: 'preprocessor', title: N('extension.preprocessorFull'), hint: N('extension.preprocessorHint') },
  { kind: 'middleware', title: N('extension.middlewareFull'), hint: N('extension.middlewareHint') },
]
const KIND_TEXT: Record<HookKind, Key> = { listen: N('extension.listen'), preprocessor: N('extension.preprocessor'), middleware: N('extension.middleware') }

const chains = computed(() =>
  KINDS.map((k) => ({ ...k, entries: chain(props.list, k.kind, order.value[k.kind]) })).filter((k) => k.entries.length),
)

/** An extension that could not be read has no id of its own: no switch. */
const switchable = (e: ExtensionInfo) => e.enabled === false || !e.error || e.version !== ''

function setOn(id: string, on: boolean) {
  off.value = on ? off.value.filter((x) => x !== id) : [...off.value.filter((x) => x !== id), id]
}

function move(kind: Exclude<HookKind, 'listen'>, from: number, to: number) {
  const shown = chain(props.list, kind, order.value[kind]).map((c) => c.hook.key)
  if (from === to || to < 0 || to >= shown.length) return
  order.value = { ...order.value, [kind]: moved(shown, order.value[kind], from, to) }
}

/** The extension asked about removing (the second press does it), and why a removal failed. */
const removing = ref<string | null>(null)
const removeError = ref('')
async function remove(e: ExtensionInfo) {
  if (removing.value !== e.id) {
    removing.value = e.id
    return
  }
  removing.value = null
  try {
    await api.extRemove(e.id)
    removeError.value = ''
    emit('removed', e.id)
  } catch (err) {
    removeError.value = host(err)
  }
}

/** The row being dragged, and where it would go. */
const drag = ref<{ kind: HookKind; from: number; over: number } | null>(null)
function drop(kind: Exclude<HookKind, 'listen'>) {
  const d = drag.value
  drag.value = null
  if (d && d.kind === kind) move(kind, d.from, d.over)
}
</script>

<template>
  <ul flex flex-col px-4 py-1 data-extension-list>
    <li
      v-for="e in list"
      :key="e.source"
      grid
      items-start
      gap-x-3
      gap-y-1
      py-2
      text-sm
      class="grid-cols-[minmax(0,1fr)_auto]"
      :data-extension-row="e.id"
    >
      <span min-w-0 break-words :class="{ 'opacity-60': !e.enabled }">
        {{ extText(e, e.name) }} <span v-if="e.version" text-muted>v{{ e.version }}</span>
      </span>
      <div flex items-center gap-2>
        <button
          type="button"
          class="btn"
          text-xs
          :data-extension-remove="e.id"
          @click="remove(e)"
          @blur="removing === e.id && (removing = null)"
        >
          {{ removing === e.id ? t('extension.confirmRemove') : t('extension.remove') }}
        </button>
        <Toggle
          v-if="switchable(e)"
          :model-value="!off.includes(e.id)"
          :label="t('extension.enable', { name: extText(e, e.name) })"
          @update:model-value="(v) => setOn(e.id, !!v)"
        />
      </div>
      <div col-span-full min-w-0 flex flex-col gap-0.5 :class="{ 'opacity-60': !e.enabled }">
        <span v-if="e.error" text-xs text-bad class="[overflow-wrap:anywhere]">{{ t('extension.notLoaded', { e: host(e.error) }) }}</span>
        <span v-else-if="!e.enabled" class="hint">{{ t('extension.disabled') }}</span>
        <span v-else-if="e.description" class="hint">{{ extText(e, e.description) }}</span>
        <span v-for="h in e.hooks" :key="h.key" class="hint" data-extension-hook>
          {{ t(KIND_TEXT[h.kind]) }}{{ t('common.sep') }}{{ extText(e, h.name) }}<template v-if="h.description">{{ t('common.colon') }}{{ extText(e, h.description) }}</template>
        </span>
        <span class="hint" font-mono break-all>{{ e.source }}</span>
      </div>
    </li>
  </ul>
  <p v-if="removeError" px-4 pb-2 text-xs text-bad>{{ t('extension.removeFailed', { e: removeError }) }}</p>

  <section v-for="c in chains" :key="c.kind" px-4 py-3 border-t border-line :data-hook-chain="c.kind">
    <b font-medium text-sm>{{ t(c.title) }}</b>
    <p class="hint" mb-2>{{ t('extension.reorderHint', { hint: t(c.hint) }) }}</p>
    <ol flex flex-col gap-1 @dragover.prevent @drop.prevent="drop(c.kind)">
      <li
        v-for="(x, i) in c.entries"
        :key="x.hook.key"
        draggable="true"
        flex
        items-center
        gap-1.5
        px-2
        py-1.5
        rounded
        border
        border-line
        bg-raised
        text-sm
        cursor-grab
        :class="{ 'outline-2 outline-accent/60': drag?.kind === c.kind && drag.over === i && drag.from !== i }"
        :data-hook="x.hook.key"
        @dragstart="drag = { kind: c.kind, from: i, over: i }"
        @dragenter="drag && drag.kind === c.kind && (drag.over = i)"
        @dragend="drag = null"
      >
        <Icon name="grip" text-muted shrink-0 />
        <span text-muted tabular-nums w-4 text-right shrink-0>{{ i + 1 }}</span>
        <span flex-1 min-w-0 flex flex-col :title="x.hook.description ? extText(x.ext, x.hook.description) : undefined">
          <span break-words>{{ extText(x.ext, x.hook.name) }}</span>
          <span text-xs text-muted break-words>{{ extText(x.ext, x.ext.name) }}</span>
        </span>
        <button
          type="button"
          class="btn-icon !px-1 !min-w-7"
          :disabled="i === 0"
          :aria-label="t('common.moveUp', { name: extText(x.ext, x.hook.name) })"
          disabled:opacity-30
          @click="move(c.kind, i, i - 1)"
        >
          <Icon name="chevron" class="rotate-180" />
        </button>
        <button
          type="button"
          class="btn-icon !px-1 !min-w-7"
          :disabled="i === c.entries.length - 1"
          :aria-label="t('common.moveDown', { name: extText(x.ext, x.hook.name) })"
          disabled:opacity-30
          @click="move(c.kind, i, i + 1)"
        >
          <Icon name="chevron" />
        </button>
      </li>
    </ol>
  </section>
</template>
