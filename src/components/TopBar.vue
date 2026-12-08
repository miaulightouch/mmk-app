<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import Icon from '@/components/Icon.vue'
import LabelSwitch from '@/components/LabelSwitch.vue'
import MenuLogo from '@/components/MenuLogo.vue'
import { inTauri, readOnly } from '@/lib/backend'
import { dur, when } from '@/lib/format'
import { t } from '@/lib/i18n'
import { useNarrow } from '@/lib/media'
import { useSideNav } from '@/lib/sidenav'
import { useAppStore } from '@/stores/app'
import { useMeterStore } from '@/stores/meter'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import { useUpdateStore } from '@/stores/update'
import type { FightSummary } from '@/types'

defineEmits<{ web: []; history: [] }>()

const meter = useMeterStore()
const names = useNamesStore()
const prefs = usePrefsStore()
const app = useAppStore()
const update = useUpdateStore()
const viewer = readOnly()
const route = useRoute()
const nav = useSideNav()

/** A newer version is on offer (see the settings' 關於) and the menu, where 設定 shows it, is closed. */
const dot = computed(() => !viewer && !!update.latest && !nav.expanded.value && nav.mode.value !== 'icon')

// A phone held upright: room for the time and place only.
const narrow = useNarrow()

// The live fight is marked with a red dot; our character's name comes first.
const label = (e: FightSummary) => {
  const head = (e.current ? '🔴 ' : '') + (e.player && !narrow.value ? `${e.player}｜` : '')
  return head + [when(e.start), names.zoneName(e.zone), narrow.value ? '' : dur(e.duration)].filter(Boolean).join(' ')
}

/** The fight on screen, as the field names it (cut short with … where it does not fit). The field opens the fights' dialog. */
const shown = computed(() => {
  if (!meter.history.length) return t('還沒有戰鬥')
  const e = meter.history.find((x) => (meter.viewingId === null ? x.current : x.id === meter.viewingId))
  return e ? label(e) : `🔴 ${t('等待戰鬥')}`
})
</script>

<template>
  <header
    class="topbar max-sm:(gap-1 px-2 py-1) short:py-1"
    flex items-center gap-2 min-w-0 px-3 py-2 bg-panel border-b border-line
  >
    <MenuLogo :dot="dot" />
    <!-- Looks like a drop-down; opens the fights' dialog, where one is picked to show or play again (and, in the app,
         deleted or saved). A page opened from another device shows and plays fights there alone. Pages about fights
         only. -->
    <button
      v-if="route.meta.combat"
      type="button"
      class="field"
      flex items-center justify-between gap-2 flex-initial w-96 min-w-0 bg-raised font-mono text-xs text-left cursor-pointer
      :title="t('戰鬥紀錄')" :aria-label="t('戰鬥紀錄')" aria-haspopup="dialog"
      @click="$emit('history')"
    >
      <span truncate>{{ shown }}</span>
      <Icon name="chevron" :size="12" text-muted shrink-0 />
    </button>
    <!-- What the page shown puts here (<Teleport defer to="#topbar-page">). -->
    <div id="topbar-page" flex items-center gap-2 min-w-0 empty:hidden></div>
    <span flex-1></span>
    <!-- A page's status or meta line, right-aligned (<PageMeta>). -->
    <div id="topbar-meta" flex items-center min-w-0 empty:hidden></div>
    <button v-if="inTauri && app.config?.webEnabled" type="button" class="btn-icon" :title="t('用手機開啟')" :aria-label="t('用手機開啟')" @click="$emit('web')">
      <Icon name="qr" :size="18" />
    </button>
    <LabelSwitch v-if="route.name === 'meter'" v-model="prefs.personal" :off-text="t('全體')" :on-text="t('個人')" :label="t('摘要卡片只算自己')" :title="t('切換摘要卡片：全體／個人')" />
  </header>
</template>
