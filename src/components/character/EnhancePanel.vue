<script setup lang="ts">
// Equipment planning: for each worn piece whose carved rune can be enhanced further, the next step's chance and what
// one try takes, against what is held (lib/enhancePlan.ts).
import { computed } from 'vue'
import { SLOT_NAMES } from '@/lib/character'
import { type Need, plans } from '@/lib/enhancePlan'
import IconOrSlot from '@/components/IconOrSlot.vue'
import { t } from '@/lib/i18n'
import { useNamesStore } from '@/stores/names'
import type { Gear, InventoryState } from '@/types'

const props = defineProps<{ gear: Gear[]; inventory: InventoryState | null | undefined }>()
const names = useNamesStore()
const rows = computed(() => plans(props.gear, props.inventory))
const itemName = (key: number) => names.names.items[key]?.name || t('character.item', { key })
const itemIcon = (key: number) => names.itemIcon(names.names.items[key])
const heldText = (n: Need) =>
  [t('barter.bag', { n: n.bag.toLocaleString() }), t('barter.storage', { n: n.storage.toLocaleString() })].join(
    t('common.listSeparator'),
  )
const pct = (v: number) => `${(Math.round(v * 1000) / 10).toString()}%`
</script>

<template>
  <section class="card" data-enhance-plan>
    <div class="card-head">
      <h2 class="card-title">{{ t('character.equipmentPlanning') }}</h2>
    </div>
    <div class="grid gap-3 px-3 pb-3">
      <p v-if="!rows.length" class="hint" data-enhance-empty>{{ t('character.noEnhanceData') }}</p>
      <ul v-else class="grid gap-2">
        <li v-for="p in rows" :key="p.gear.slot" rounded-lg border border-line bg-raised p-2 data-enhance-row>
          <p text-sm font-semibold>
            {{ names.gearName(p.gear.key) }} <span class="hint" font-normal>{{ t(SLOT_NAMES[p.gear.slot]) }}</span>
          </p>
          <p text-sm data-step>
            {{ t('character.enhanceStep', { from: p.gear.enhance, to: p.step.step, n: pct(p.step.success) }) }}
          </p>
          <div class="mt-1 h-1.5 overflow-hidden rounded-full bg-bg" data-bar>
            <div class="h-full bg-self" :style="{ width: `${Math.round(p.progress * 100)}%` }" />
          </div>
          <p class="hint" text-xs data-estimate>{{ t('character.barEstimate') }}</p>
          <ul class="grid gap-1" mt-1>
            <li v-for="n in p.needs" :key="n.key" flex items-start gap-2 text-sm data-need>
              <IconOrSlot :src="itemIcon(n.key)" w-6 h-6 shrink-0 object-contain />
              <span min-w-0 break-words>
                {{ t('common.countOf', { name: itemName(n.key), n: n.amount.toLocaleString() }) }}
                <span class="hint">{{ heldText(n) }}</span>
                <b v-if="n.lacking" class="text-bad" ml-1 data-lacking>
                  {{ t('character.lacking', { n: n.lacking.toLocaleString() }) }}
                </b>
              </span>
            </li>
            <li v-if="p.catalyst" flex items-start gap-2 text-sm data-catalyst>
              <IconOrSlot :src="itemIcon(p.catalyst.key)" w-6 h-6 shrink-0 object-contain />
              <span min-w-0 break-words>
                {{ t('common.countOf', { name: itemName(p.catalyst.key), n: p.catalyst.amount.toLocaleString() }) }}
                <span class="hint">{{ t('character.optionalHeld', { held: heldText(p.catalyst) }) }}</span>
              </span>
            </li>
            <li v-if="p.gold" text-sm data-gold>{{ t('character.gold') }} {{ p.gold.toLocaleString() }}</li>
          </ul>
        </li>
      </ul>
      <p v-if="rows.length" class="hint" text-xs>{{ t('character.perTry') }}</p>
    </div>
  </section>
</template>
