<script setup lang="ts">
import { computed, ref, useTemplateRef } from 'vue'
import SummaryCards from '@/components/meter/SummaryCards.vue'
import ActorTable from '@/components/meter/ActorTable.vue'
import DpsChart from '@/components/meter/DpsChart.vue'
import DetailPanel from '@/components/meter/DetailPanel.vue'
import { usePersisted } from '@/lib/persisted'
import { t } from '@/lib/i18n'

// Share of the resizable height given to the ranking/chart row; the rest goes to the detail table.
const DEFAULT = 0.52
const clamp = (f: number) => Math.min(0.8, Math.max(0.2, f))
/** Remembered once a drag ends; split follows the pointer meanwhile. */
const stored = usePersisted('mmk.split', DEFAULT)
const split = ref(clamp(stored.value || DEFAULT))
// The rows: summary, ranking and chart, the splitter, the detail table. Shares of the height that is left
// (fr factors add up to at least 1, to take all of it), each row with the least it needs.
const style = computed(() => ({ gridTemplateRows: `auto minmax(150px, ${split.value * 2}fr) 0 minmax(170px, ${(1 - split.value) * 2}fr)` }))

const row = useTemplateRef('row')
const detail = useTemplateRef('detail')

function drag(e: PointerEvent) {
  const handle = e.currentTarget as HTMLElement
  const r = row.value
  const d = detail.value?.$el as HTMLElement | undefined
  if (!r || !d) return
  handle.setPointerCapture(e.pointerId)
  const top = r.getBoundingClientRect().top
  const bottom = d.getBoundingClientRect().bottom
  const room = bottom - top - handle.getBoundingClientRect().height
  const move = (ev: PointerEvent) => {
    split.value = clamp((ev.clientY - top) / room)
  }
  const up = () => {
    handle.removeEventListener('pointermove', move)
    handle.removeEventListener('pointerup', up)
    stored.value = split.value
  }
  handle.addEventListener('pointermove', move)
  handle.addEventListener('pointerup', up)
}

function reset() {
  split.value = stored.value = DEFAULT
}
</script>

<template>
  <!-- One spacing for the edges and between panels (half above and below the splitter, which takes none).
       Narrow, or short: the panels stack and the page scrolls. -->
  <main
    class="page max-sm:(flex flex-col gap-2) short:(flex flex-col gap-2)"
    grid gap-x-2 gap-y-1 p-2 min-h-0 overflow-auto
    :style="style"
  >
    <SummaryCards mb-1 max-sm:mb-0 short:mb-0 shrink-0 />
    <!-- The ranking a little wider than the chart (8 : 7); one above the other on a phone. -->
    <section ref="row" grid grid-cols-15 gap-2 min-h-0 max-sm:shrink-0 short:shrink-0>
      <ActorTable col-span-8 class="max-sm:(col-span-15 min-h-32) short:min-h-32" />
      <!-- Its value box may reach over the splitter. -->
      <DpsChart z-2 col-span-7 class="max-sm:(col-span-15 min-h-48) short:min-h-40" />
    </section>
    <div
      class="group -my-1.5"
      :title="t('meter.resizeHint')"
      grid place-items-center h-3 z-2 cursor-row-resize touch-none max-sm:hidden short:hidden
      @pointerdown.prevent="drag"
      @dblclick="reset"
    >
      <i w-11 h-1 rounded-full bg-line transition-colors class="group-hover:bg-muted group-active:bg-muted"></i>
    </div>
    <DetailPanel ref="detail" class="max-sm:(shrink-0 min-h-40) short:(shrink-0 min-h-40)" />
  </main>
</template>