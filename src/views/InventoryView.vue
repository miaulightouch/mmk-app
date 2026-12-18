<script setup lang="ts">
import { create } from '@bufbuild/protobuf'
import { computed, ref, shallowRef, watch } from 'vue'
import { queryContent } from '../core/content'
import { useCoreStore } from '../stores/core'
import {
  ContentQuerySchema, ContentStatus, InventoryDetails_Location as Location, NameKind,
  type InventoryDetails, type InventoryDetails_Row as Row,
} from '../proto/gen/mmk_pb'
import { useSettingsStore } from '../stores/settings'
import PlayerSearch from './PlayerSearch.vue'
import WalletView from './WalletView.vue'

const props = defineProps<{ details: InventoryDetails, updatedItems?: ReadonlySet<bigint> }>()
const core = useCoreStore()
const settings = useSettingsStore()
const messages = {
  'zh-TW': {
    updated: '快照後更新', only: '只顯示快照後更新的物品',
    places: ['穿戴中', '背包', '角色倉庫', '帳號倉庫'],
    slots: ['主手','頭部','腿部','身體','腰部','手部','腳部','左戒指','右戒指','其他','徽章'],
    names: ['裝備', '消耗品', '鑲嵌物'], weight: '負重', enhance: '欄位強化', durability: '耐久',
    rune: '符文效果', sockets: '鑲嵌', dye: '染色', search: '搜尋名稱或代號', empty: '沒有符合的物品',
    more: '顯示更多', loading: '讀取名稱中…', missing: '未取得名稱的物品顯示代號', retry: '重試',
  },
  ja: {
    updated: '記録後に更新', only: '記録後に更新したアイテムのみ',
    places: ['装着中', 'バッグ', 'キャラ倉庫', '共有倉庫'],
    slots: ['メイン', '頭','脚','胴','腰','手','足','左指','右指','その他','紋章'],
    names: ['装備', '消耗品', '装着アイテム'], weight: '重量', enhance: 'スロット強化', durability: '耐久',
    rune: 'ルーン効果', sockets: 'ソケット', dye: '染色', search: '名前または番号で検索', empty: 'アイテムなし',
    more: 'さらに表示', loading: '名前を取得中…', missing: '不明な名前は番号で表示', retry: '再試行',
  },
  en: {
    updated: 'Updated since snapshot', only: 'Show only items updated since snapshot',
    places: ['Equipped', 'Bag', 'Personal storage', 'Shared storage'],
    slots: ['Main hand','Head','Legs','Body','Waist','Hands','Feet','Left ring','Right ring','Other','Emblem'],
    names: ['Equipment', 'Consumables', 'Socketables'], weight: 'Weight', enhance: 'Slot upgrade', durability: 'Durability',
    rune: 'Rune effect', sockets: 'Sockets', dye: 'Dyes', search: 'Search by name or code', empty: 'No matching items',
    more: 'Show more', loading: 'Loading names…', missing: 'Codes shown for unknown names', retry: 'Retry',
  },
}
const labels = computed(() => messages[settings.locale])
const locations = [Location.WORN, Location.BAG, Location.PERSONAL, Location.SHARED]
const kinds = [NameKind.EQUIPMENT, NameKind.ITEM, NameKind.SOCKETABLE]
const selected = ref(Location.WORN)
const search = ref('')
const limit = ref(40)
const onlyUpdated = ref(false)
const names = shallowRef(new Map<string, string>())
const loading = ref(false)
const incomplete = ref(false)
const retry = ref(0)
const current = () => [core.combatFacts.processGeneration, core.combatFacts.sourceGeneration] as const
const token = (kind: NameKind, id: number) => kind + '/' + id
const display = (kind: NameKind, id: number) => names.value.get(token(kind, id)) ?? '#' + id
const hex = (rgb: number) => '#' + rgb.toString(16).padStart(6, '0')

// A quantity or weight change needs no new name lookup.
const nameKeys = computed(() => props.details.rows.map(row =>
  [row.kind, row.sheet, row.rune, ...row.sockets.map(s => s.sheet)].join('/')).join('|'))
watch([nameKeys, () => current()[0], () => current()[1], () => core.character.region, retry],
  async ([, , sourceGeneration, region], _, cleanup) => {
    let cancelled = false
    cleanup(() => { cancelled = true })
    names.value = new Map()
    incomplete.value = false
    loading.value = false
    if (!sourceGeneration || !region) return
    const unique = new Map<string, { kind: NameKind, key: string }>()
    function add(kind: NameKind, id: number) {
      unique.set(token(kind, id), { kind, key: kind === NameKind.JEWEL_OR_RUNE ? 'rune:' + id : String(id) })
    }
    for (const row of props.details.rows) {
      add(row.kind, row.sheet)
      if (row.rune != null) add(NameKind.JEWEL_OR_RUNE, row.rune)
      for (const gem of row.sockets) add(NameKind.SOCKETABLE, gem.sheet)
    }
    const entries = [...unique]
    const resolved = new Map<string, string>()
    loading.value = true
    try {
      for (let i = 0; i < entries.length; i += 512) {
        const part = entries.slice(i, i + 512)
        const query = create(ContentQuerySchema, {
          region, sourceGeneration,
          body: { case: 'names', value: { keys: part.map(([, key]) => key) } },
        })
        for (let attempt = 0; attempt < 12 && !cancelled; attempt++) {
          const result = await queryContent(query, current)
          if (cancelled) return
          if (result.status === ContentStatus.BUSY || result.status === ContentStatus.NOT_READY) {
            await new Promise(resolve => setTimeout(resolve, 250))
            continue
          }
          if (result.body.case === 'names') {
            const items = result.body.value.items
            part.forEach(([key], n) => {
              const item = items[n]
              if (item?.status === ContentStatus.OK && item.text) resolved.set(key, item.text)
            })
          }
          break
        }
      }
    } catch {
      // Keep the snapshot readable by public sheet code if the service is offline.
    } finally {
      if (!cancelled) {
        names.value = resolved
        incomplete.value = resolved.size !== entries.length
        loading.value = false
      }
    }
  }, { immediate: true })

const weights = computed(() => {
  const { weight, maxWeight, personalWeight, sharedWeight } = props.details
  const fmt = (n?: number) => n?.toLocaleString(settings.locale, { maximumFractionDigits: 2 }) ?? '—'
  return ['', fmt(weight) + ' / ' + fmt(maxWeight), fmt(personalWeight), fmt(sharedWeight)]
})
function matches(row: Row, text: string) {
  const test = (kind: NameKind, id: number) =>
    String(id).includes(text) || display(kind, id).toLocaleLowerCase(settings.locale).includes(text)
  return !text || test(row.kind, row.sheet) ||
    (row.rune != null && test(NameKind.JEWEL_OR_RUNE, row.rune)) ||
    row.sockets.some(gem => test(NameKind.SOCKETABLE, gem.sheet))
}
const groups = computed(() => {
  const query = search.value.trim().toLocaleLowerCase(settings.locale)
  const rows = props.details.rows.filter(row =>
    (!onlyUpdated.value || props.updatedItems?.has(row.rowKey)) && matches(row, query))
  return locations.map(location => rows.filter(row => row.location === location))
})
const rows = computed(() => groups.value[locations.indexOf(selected.value)] ?? [])
watch(() => props.updatedItems?.size, n => { if (!n) onlyUpdated.value = false })
watch(() => core.playerSession, () => {
  search.value = ''
  onlyUpdated.value = false
})
watch([search, selected, onlyUpdated, () => core.playerSession], () => { limit.value = 40 })
</script>

<template>
  <div class="inventory">
    <WalletView v-if="details.wallet" :wallet="details.wallet" />
    <PlayerSearch :key="core.playerSession" v-model="search" :label="labels.search" />
    <label v-if="updatedItems?.size"><input v-model="onlyUpdated" type="checkbox" /> {{ labels.only }}</label>
    <div class="places">
      <button v-for="(place, i) in locations" :key="place" :aria-pressed="selected === place"
        @click="selected = place">{{ labels.places[i] }} · {{ groups[i]?.length }}</button>
    </div>
    <p v-if="selected !== Location.WORN">{{ labels.weight }}　{{ weights[selected - 1] }}</p>
    <p v-if="loading" role="status">{{ labels.loading }}</p>
    <p v-else-if="incomplete" role="status">{{ labels.missing }} <button @click="retry++">{{ labels.retry }}</button></p>
    <p v-if="!rows.length && !loading">{{ labels.empty }}</p>
    <ul>
      <li v-for="(row, index) in rows.slice(0, limit)" :key="index">
        <span>{{ labels.slots[(row.slot ?? 0) - 101] ?? labels.names[kinds.indexOf(row.kind)] }}</span>
        <div>
          <strong>{{ display(row.kind, row.sheet) }}</strong>
          <small v-if="updatedItems?.has(row.rowKey)"> · {{ labels.updated }}</small>
          <div v-if="row.kind === NameKind.EQUIPMENT" class="stats">
            <span v-if="row.enhancement != null">{{ labels.enhance }} +{{ row.enhancement }}</span>
            <span>{{ labels.durability }} {{ row.durability ?? '—' }}</span>
            <span v-if="row.socketCount != null">{{ labels.sockets }} {{ row.sockets.length }}/{{ row.socketCount }}</span>
          </div>
          <div v-if="row.rune != null">{{ labels.rune }} · {{ display(NameKind.JEWEL_OR_RUNE, row.rune) }}
            <template v-if="row.runeLevel != null">+{{ row.runeLevel }}</template>
          </div>
          <div v-for="gem in row.sockets" :key="gem.position">
            {{ labels.sockets }} {{ gem.position }} · {{ display(NameKind.SOCKETABLE, gem.sheet) }}
          </div>
          <div v-if="row.dyes.length" class="stats">{{ labels.dye }}
            <span v-for="dye in row.dyes" :key="dye.position">
              <i :style="{ backgroundColor: hex(dye.rgb) }"></i>{{ dye.position }} · {{ hex(dye.rgb) }}
            </span>
          </div>
        </div>
        <strong v-if="row.kind !== NameKind.EQUIPMENT">× {{ row.quantity.toLocaleString(settings.locale) }}</strong>
      </li>
    </ul>
    <button v-if="rows.length > limit" @click="limit += 40">{{ labels.more }}</button>
  </div>
</template>

<style scoped>
.inventory { font-size: 14px; color: #ccbeaa }
input, button { background: #161411; border: 1px solid #68543b; border-radius: 7px; padding: 7px 12px; color: inherit }
label { display: block; margin-top: 10px }
input[type=search] { width: 100%; box-sizing: border-box }
button { cursor: pointer }
button[aria-pressed="true"] { color: #221e18; background: #ecc887 }
.places, .stats { display: flex; flex-wrap: wrap; gap: 4px 12px }
.places { margin: 12px 0 }
ul { margin: 8px 0; padding: 0; max-height: 60vh; overflow: auto }
li { border-top: 1px solid #514432; padding: 12px 0; display: grid; grid-template-columns: 19% 1fr auto; gap: 10px }
li > span { color: #ecc887 }
strong { color: #f5ead7; font-size: 15px }
i { display: inline-block; width: 12px; height: 12px; border: 1px solid #ccc; margin-right: 5px; border-radius: 3px }
</style>
