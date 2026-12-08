<script setup lang="ts">
// A dialog over the page (Reka UI Dialog): a title, the content, and a row of actions at the foot.
// The overlay centers it and keeps it clear of the window's edges. A column, so a scrolling list in it
// gives up height first and the actions stay on screen in a short window.
import { DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from 'reka-ui'

const open = defineModel<boolean>('open', { required: true })
defineProps<{
  title: string
  /** Read out with the title; not shown. */ description?: string
  /** Only as wide as its content (a question and a button), not the usual width. */ narrow?: boolean
}>()

// Focus the dialog itself, not its first control: Safari rings a control focused that way, as if picked.
function focusSelf(e: Event) {
  e.preventDefault()
  ;(e.target as HTMLElement | null)?.focus()
}
</script>

<template>
  <DialogRoot v-model:open="open">
    <DialogPortal>
      <DialogOverlay fixed inset-0 z-40 flex items-center justify-center p-4 max-sm:p-2 class="bg-black/50">
        <DialogContent
          class="@container"
          flex flex-col gap-3 max-h-full overflow-auto px-6 py-4 max-sm:p-3
          bg-panel text-text border border-line rounded-xl shadow-2xl shadow-black outline-none
          :class="narrow ? 'w-fit min-w-64 max-w-[min(24rem,100%)]' : 'w-lg max-w-full'"
          @open-auto-focus="focusSelf"
        >
          <DialogTitle text-base font-semibold>{{ title }}</DialogTitle>
          <DialogDescription v-if="description" sr-only>{{ description }}</DialogDescription>
          <slot></slot>
          <div v-if="$slots.actions" flex justify-end gap-2><slot name="actions"></slot></div>
        </DialogContent>
      </DialogOverlay>
    </DialogPortal>
  </DialogRoot>
</template>
