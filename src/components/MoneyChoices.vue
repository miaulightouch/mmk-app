<script setup lang="ts">
// Which wallet moneys the character page shows: one switch each. Only the moneys a wallet was seen to hold are listed
// (the others are not read). Changed at once, for the settings pages and the character page's own dialog alike.
import { computed, onMounted } from 'vue'
import IconOrSlot from '@/components/IconOrSlot.vue'
import Toggle from '@/components/ui/Toggle.vue'
import { seenMoneys } from '@/lib/character'
import { t } from '@/lib/i18n'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import { useProgressStore } from '@/stores/progress'

const prefs = usePrefsStore()
const names = useNamesStore()
const progress = useProgressStore()
onMounted(() => progress.load())

const moneys = computed(() =>
  seenMoneys(progress.progress.characters).map((money) => {
    const info = names.names.moneys?.[money]
    return {
      money,
      name: info?.name || t('common.currencyLabel', { key: money }),
      icon: names.itemIcon(info),
    }
  }),
)
const shown = (money: number) => !prefs.hiddenMoneys.includes(money)
function show(money: number, on: boolean | undefined) {
  const hidden = new Set(prefs.hiddenMoneys)
  if (on) hidden.delete(money)
  else hidden.add(money)
  void prefs.setPrefs({ hiddenMoneys: [...hidden].sort((a, b) => a - b) })
}
</script>

<template>
  <ul v-if="moneys.length" grid gap-2 data-money-choices>
    <li v-for="m in moneys" :key="m.money" flex items-center gap-2 :data-money-choice="m.money">
      <IconOrSlot :src="m.icon" w-6 h-6 object-contain />
      <span flex-1 min-w-0 break-words>{{ m.name }}</span>
      <Toggle :model-value="shown(m.money)" :label="m.name" @update:model-value="show(m.money, $event)" />
    </li>
  </ul>
  <p v-else class="hint" data-money-choices-empty>{{ t('items.noWallet') }}</p>
</template>
