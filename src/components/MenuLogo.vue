<script setup lang="ts">
// The start of the top bar: the side menu's button, then the logo (MMK's three rising bars), which is not a button.
// The button draws a window with its side column, filled while the menu's names show (components/SideNav.vue,
// lib/sidenav.ts).
import { useSideNav } from '@/lib/sidenav'
import { t } from '@/lib/i18n'

/** `dot`: something in the menu wants a look (a newer version, under 設定). `head`: the logo alone (the drawer's head). */
defineProps<{ dot?: boolean; head?: boolean }>()
const nav = useSideNav()
</script>

<template>
  <div flex items-center gap-1 shrink-0>
    <button
      v-if="!head"
      type="button"
      data-menu-button
      class="btn-ghost"
      relative size-8 hover:bg-raised
      :title="nav.expanded.value ? t('nav.collapseMenu') : t('nav.menu')"
      :aria-label="t('nav.menu')"
      :aria-expanded="nav.expanded.value"
      @click="nav.toggle()"
    >
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" aria-hidden="true">
        <rect x="3" y="4" width="18" height="16" rx="2.5" />
        <path d="M9 4v16" />
        <rect x="4" y="5" width="5" height="14" rx="1.2" fill="currentColor" stroke="none" class="transition-opacity duration-200 motion-reduce:transition-none" :opacity="nav.expanded.value ? 1 : 0" />
      </svg>
      <span v-if="dot" absolute top-0.5 right-0.5 size-2 rounded-full bg-accent ring-2 ring-panel aria-hidden="true"></span>
    </button>
    <span flex items-center gap-2 px-1 text-base font-bold tracking-wide whitespace-nowrap>
      <span inline-flex items-end gap-0.5 h-4 aria-hidden="true"><i w-1 h-2 rounded-xs bg-accent></i><i w-1 h-3 rounded-xs bg-accent></i><i w-1 h-4 rounded-xs bg-accent></i></span>
      <span>MMK</span>
    </span>
  </div>
</template>
