<script setup lang="ts">
import { ref } from 'vue'
import { useCombatStore } from '../stores/combat'
import { strings } from '../combat/i18n'
import CombatPanels from '../combat/CombatPanels.vue'
import HitPanel from '../combat/HitPanel.vue'

const store = useCombatStore()
const hitTab = defineModel<boolean>('hitTab')
const selected = ref<string>()

function inspect(id: string) {
  selected.value = id
  hitTab.value = true
}
</script>

<template>
  <template v-if="store.encounter">
    <CombatPanels v-show="!hitTab" id="dps" role="tabpanel" aria-labelledby="tab-dps" analysis
                  :data="store.encounter" @inspect="inspect"/>
    <HitPanel v-if="hitTab" id="single" role="tabpanel" aria-labelledby="tab-hit" :data="store.encounter"
              :selected="selected" @select="selected = $event"/>
  </template>
  <div v-else-if="hitTab" id="single" class="m-auto text-stone-400" role="tabpanel" aria-labelledby="tab-hit">
    {{ strings[store.locale].noDamage }}
  </div>
</template>
