<script setup lang="ts">
// An extension's page: its own module draws into the element below (lib/extensions.ts).
import { computed, onBeforeUnmount, ref, useTemplateRef, watch } from 'vue'
import { extText, loadPage, makeHost, useExtensions } from '@/lib/extensions'
import { host as hostText, lang, t } from '@/lib/i18n'
import { report } from '@/lib/report'

const props = defineProps<{ id: string; page: string }>()
const list = useExtensions()
const info = computed(() => list.value.find((e) => e.id === props.id && !e.error && e.ui))
const el = useTemplateRef<HTMLElement>('el')
const error = ref('')
let cleanup: (() => void) | null = null

function close() {
  try {
    cleanup?.()
  } catch (e) {
    report('extension cleanup')(e)
  }
  cleanup = null
  if (el.value) el.value.replaceChildren()
}

watch(
  // Shown again in another language: its page reads host.lang and host.t when it is shown.
  [info, () => props.page, el, lang],
  async ([i, page, target]) => {
    close()
    error.value = ''
    if (!i || !target) return
    const { host, dispose } = makeHost(i, page)
    cleanup = dispose
    try {
      const m = await loadPage(i)
      const done = await m.mount(target, host)
      cleanup = () => {
        if (typeof done === 'function') done()
        dispose()
      }
    } catch (e) {
      error.value = t('extension.showFailed', { name: extText(i, i.name), e: hostText(e) })
    }
  },
  { immediate: true },
)
onBeforeUnmount(close)
</script>

<template>
  <main class="page" min-h-0 overflow-auto data-extension-page :data-extension="id">
    <p v-if="error" p-4 text-bad>{{ error }}</p>
    <p v-else-if="!info && list.length" p-4 text-muted>{{ t('extension.pageNotFound') }}</p>
    <div ref="el"></div>
  </main>
</template>
