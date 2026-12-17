<script setup lang="ts">
import { computed } from 'vue'
import { clock, strings } from '../combat/i18n'
import { targetKey } from '../combat/client'
import { createAliases, percent, ratio } from '../combat/trends'
import { desktopText } from '../settings/desktop'
import MiniMap from './MiniMap.vue'
import type { Snapshot } from './snapshot'

const props = defineProps<Snapshot>()
const text = computed(() => strings[props.locale])
const countdown = computed(() => {
  const s = props.workSeconds
  if (!s || s <= 0) return ''
  return [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60]
    .map(n => String(n).padStart(2, '0')).join(':')
})
const session = computed(() => targetKey(props.damage?.target))
let key: string | undefined
let aliases = createAliases()
const rows = computed(() => {
  if (key !== session.value) {
    key = session.value
    aliases = createAliases()
  }
  const data = props.damage
  if (!data) return []
  return data.rows.map(row => ({
    ...aliases(row.instanceId),
    amount: row.damage === null ? '—' : BigInt(row.damage).toLocaleString(props.locale),
    share: percent(ratio(row.damage, data.total)),
    width: percent(ratio(row.damage, data.rows[0]?.damage ?? null) ?? 0),
  }))
})
</script>

<template>
  <main v-if="minimap || damage || countdown || reminders?.length || notice" :lang="locale">
    <header v-if="countdown">{{ desktopText[locale].work }} <time>{{ countdown }}</time></header>
    <strong v-for="kind in reminders" :key="kind">{{ desktopText[locale][`${kind}Notice`] }}</strong>
    <template v-if="damage">
      <header>{{ text.ranking }} · {{ damage.count }} {{ text.people }}
        <time v-if="damage.duration">{{ clock(BigInt(damage.duration)) }}</time>
      </header>
      <div v-for="row in rows" :key="row.name" :style="{ color:row.color }">
        <span>{{ row.name }}</span>
        <i :style="{ width: row.width }"/>
        <span>{{ row.share }}</span>
        <b>{{ row.amount }}</b>
      </div>
      <footer>
        {{ text.decode[damage.protocolVersionState] }}
        <template v-if="damage.completeness === 'incomplete'"> · {{ text.incomplete }}</template>
        <template v-if="damage.estimated"> · {{ text.estimated }}</template>
      </footer>
    </template>
    <strong v-if="notice && !reminders?.length">{{ desktopText[locale].notice }}</strong>
    <MiniMap class="map" v-if="minimap" :map="minimap" :locale="locale" />
  </main>
</template>

<style scoped>
main {
  padding: 10px 12px; border-radius: 10px; color: #fafaf9; background: rgb(20 18 16 / .86);
  font: 14px/1.4 system-ui; font-variant-numeric: tabular-nums;
}
header, strong { display: block; color: #facc15; font-weight: 650 }
time { float: right }
div { display: grid; grid-template-columns: 3em 1fr 4em 8em; align-items: center; gap: 5px; height: 22px }
i { height: 5px; border-radius: 5px; background: currentColor }
b, span:last-of-type { color: #fafaf9; text-align: right; overflow: hidden; text-overflow: ellipsis }
footer { color: #d6d3d1; font-size: 12px; margin-top: 4px }
/* Small game windows keep the existing 240px overlay during combat. */
@media (max-height: 380px) {
  footer ~ .map { display: none }
}
</style>
