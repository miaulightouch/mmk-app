<script setup lang="ts">
import * as L from 'leaflet'
import 'leaflet/dist/leaflet.css'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useCoreStore } from '../stores/core'
import { useSettingsStore } from '../stores/settings'

const { character } = useCoreStore()
const settings = useSettingsStore()
const labels = computed(() => ({
  'zh-TW': ['座標圖 · 最後觀測','本人','隊友','標記目前位置','清除標記','顯示全部','本區標記'],
  ja: ['座標図 · 最終観測','自分','仲間','現在位置を記録','記録を消去','全体表示','エリア内の記録'],
  en: ['Coordinates · last observed','You','Party','Mark here','Clear pins','Fit all','Area pins'],
} as const)[settings.locale])
const container = ref<HTMLElement>()
const points = computed(() => [
  { p: character.position, name: labels.value[1], color: '#00776a' },
  ...character.members.map((p,i) => ({ p, name: labels.value[2] + ' ' + (i+1), color: '#305cad' })),
  ...character.pins.map((p,i) => ({ p, name: '★ ' + (i+1), color: '#ac5900' })),
])
let map: L.Map | undefined
let markers: L.LayerGroup
let resize: ResizeObserver | undefined
function fit() {
  const bounds = L.latLngBounds([])
  for (const { p } of points.value) if (p) bounds.extend([p.y,p.x])
  if (bounds.isValid()) map?.fitBounds(bounds, { padding: [42,42], maxZoom: 3, animate: false })
}
function draw() {
  if (!map) return
  markers.clearLayers()
  for (const { p, name, color } of points.value) {
    if (!p) continue
    const icon = L.divIcon({ className: 'map-dot', html: '<span style="background:'+color+'"></span>' })
    L.marker([p.y,p.x], { icon, title: name, alt: name }).bindTooltip(name, { permanent: true }).addTo(markers)
  }
  if (map.getZoom() === undefined) fit()
  else if (character.position && !map.getBounds().contains([character.position.y,character.position.x])) fit()
}
onMounted(() => {
  map = L.map(container.value!, { crs: L.CRS.Simple, minZoom: -32, maxZoom: 12, attributionControl: false, scrollWheelZoom: false })
  markers = L.layerGroup().addTo(map)
  if (typeof ResizeObserver !== 'undefined') {
    resize = new ResizeObserver(() => { map?.invalidateSize(); fit() })
    resize.observe(container.value!)
  }
  draw()
})
watch(points, draw)
onUnmounted(() => { resize?.disconnect(); map?.remove() })
</script>

<template>
  <div class="party-map">
    <strong>{{ labels[0] }}</strong>
    <div ref="container" class="plot" />
    <button @click="fit">{{ labels[5] }}</button>
    <button :disabled="!character.position?.zoneGeneration || character.pins.length >= 32" @click="character.mark()">{{ labels[3] }}</button>
    <button :disabled="!character.pins.length" @click="character.pins = []">{{ labels[4] }}</button>
    {{ labels[6] }} {{ character.pins.length }}/32
    <div v-for="({ p, name, color },i) in points" :key="i">
      <span :style="{color}">●</span> {{ name }}
      <template v-if="p"> · X {{ p.x.toFixed(2) }} · Y {{ p.y.toFixed(2) }}</template>
      <template v-else> —</template>
    </div>
  </div>
</template>

<style scoped>
.party-map { margin: 1rem 0; font-variant-numeric: tabular-nums }
.plot { height: 260px; margin: .6rem 0; z-index: 0; background: radial-gradient(#bdcfcf 1px, transparent 1px) 0 0 / 24px 24px #eff6f6 }
.plot :deep(.map-dot span) { display: block; width: 12px; height: 12px; border-radius: 50%; box-shadow: 0 0 0 2px white }
button { padding: .4rem; margin: 0 .4rem .5rem 0 }
</style>
