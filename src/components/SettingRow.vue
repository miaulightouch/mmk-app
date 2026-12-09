<script setup lang="ts">
// One setting: its name and what it does on the left, its control on the right (under it only when it does not fit
// beside the name, which on a phone is given little room so a drop-down or a field sits beside it).
// A switch's row is a <label>, so a tap anywhere on the row flips it.
defineProps<{
  title: string
  hint?: string
  /** The hint on one line, cut short (its whole text in the tooltip). */
  oneLine?: boolean
  /** The hint is an error. */
  error?: boolean
  /** The hint says how something under way stands: read out when it changes (kept in place, empty too). */
  live?: boolean
  /** Dimmed: the setting does nothing until another one is turned on. */
  off?: boolean
  /** The control is a switch. */
  toggle?: boolean
  /** Controls wrap onto more lines when they do not fit. */
  wrap?: boolean
  /** Controls on a line of their own under the name, however wide the window (a row of several). */
  below?: boolean
  /** On a phone too the controls stay beside the name (they are small: icon buttons). */
  keep?: boolean
}>()
</script>

<template>
  <component :is="toggle ? 'label' : 'div'" flex items-center gap-4 px-4 py-3 min-h-14 :class="{ 'max-sm:(flex-wrap gap-x-3 gap-y-2)': !keep, 'max-sm:gap-3': keep, 'cursor-pointer': toggle, 'flex-wrap gap-y-2': below }">
    <div flex-1 min-w-0 grid gap-0.5 :class="{ 'opacity-50': off, 'basis-full': below, 'basis-40 max-sm:basis-24': !below }">
      <b font-medium>{{ title }}</b>
      <small v-if="hint || live" :role="live ? 'status' : undefined" text-xs leading-snug :class="['[overflow-wrap:anywhere]', error ? 'text-bad' : 'text-muted', oneLine ? 'truncate' : '']" :title="oneLine ? hint : undefined">{{ hint }}</small>
    </div>
    <div flex items-center gap-2 :class="below ? 'grow flex-wrap' : wrap ? 'grow flex-wrap justify-end' : 'shrink-0'">
      <slot></slot>
    </div>
  </component>
</template>
