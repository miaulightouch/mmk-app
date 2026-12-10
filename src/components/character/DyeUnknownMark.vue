<script setup lang="ts">
// On an item icon drawn in grey because its dye is not known: says so, so the grey is not taken for its colours.
// The parent is `relative`; the mark sits in the icon's upper left corner (inside it: a tile may clip what overflows).
import { t } from '@/lib/i18n'
</script>

<template>
  <span
    absolute
    left-0.5
    top-0.5
    grid
    place-items-center
    w-4
    h-4
    rounded-full
    border
    border-line
    bg-raised
    text-muted
    text-2.5
    leading-none
    font-bold
    :title="t('character.dyeUnknown')"
    :aria-label="t('character.dyeUnknown')"
    role="img"
    data-dye-unknown
    >?</span
  >
</template>
