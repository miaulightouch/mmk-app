<script setup lang="ts">
import { computed } from 'vue'
import type { Wallet, Wallet_Split } from '../proto/gen/mmk_pb'
import { useSettingsStore } from '../stores/settings'

const props = defineProps<{ wallet: Wallet }>()
const settings = useSettingsStore()
const labels = computed(() => ({
  'zh-TW': { title: '貨幣', paid: '付費', free: '免費', raid: '深淵團本', note: '顯示快照及後續收到的餘額。部分名稱暫譯或使用代號。' },
  ja: { title: '通貨', paid: '有償', free: '無償', raid: '深淵レイド', note: '記録後に受信した残高も反映します。一部は仮訳または番号で表示します。' },
  en: { title: 'Currencies', paid: 'Paid', free: 'Free', raid: 'Abyss raid', note: 'Balances include updates received since the snapshot. Some names are provisional or shown as codes.' },
})[settings.locale])

function local(zh: string, ja: string, en: string) {
  return { 'zh-TW': zh, ja, en }[settings.locale]
}
function format(amount?: bigint) {
  return amount?.toLocaleString(settings.locale) ?? '—'
}
const rows = computed(() => {
  const w = props.wallet
  const result: { label: string, value: string, split?: Wallet_Split }[] = []
  function split(label: string, parts?: Wallet_Split) {
    if (!parts) return
    const { paid, free } = parts
    const total = paid != null && free != null ? paid + free : undefined
    result.push({ label, value: format(total), split: parts })
  }
  function amount(label: string, balance?: bigint) {
    if (balance != null) result.push({ label, value: format(balance) })
  }
  split(local('金幣', 'ゴールド', 'Gold'), w.gold)
  split('mCash', w.mCash)
  split('DECA', w.deca)
  split('WECA', w.weca)
  amount(local('商店點數', 'ショップポイント', 'Shop points'), w.shopPoints)
  amount(local('禮包點數', 'パッケージポイント', 'Package points'), w.packagePoints)
  amount(local('公會幣', 'ギルドコイン', 'Guild coins'), w.guildCoins)
  amount(local('銀幣', '銀貨', 'Silver coins'), w.silverCoins)
  amount('passDeep', w.deepPasses)
  amount(local('貓咪代幣', '猫トークン', 'Cat tokens'), w.catTokens)
  amount(local('更新券', '更新券', 'Renewal tickets'), w.renewalTickets)
  amount(local('討伐代幣', '討伐トークン', 'Monster tokens'), w.monsterTokens)
  amount(local('愛心代幣', 'ハートトークン', 'Heart tokens'), w.heartTokens)
  amount(local('紅色靈魂', '赤い魂', 'Red souls'), w.redSouls)
  amount(local('藍色靈魂', '青い魂', 'Blue souls'), w.blueSouls)
  amount(local('黃色靈魂', '黄色い魂', 'Yellow souls'), w.yellowSouls)
  amount(local('回憶篇章幣', 'メモリアルサガコイン', 'Memorial saga coins'), w.sagaCoins)
  for (const raid of w.raids) amount(labels.value.raid + ' #' + raid.code, raid.amount)
  return result
})
</script>

<template>
  <details class="wallet" v-if="rows.length">
    <summary>{{ labels.title }} · {{ rows.length }}</summary>
    <p>{{ labels.note }}</p>
    <dl>
      <div v-for="(row, i) in rows" :key="i">
        <dt>{{ row.label }}</dt>
        <dd>{{ row.value }}</dd>
        <dd class="split" v-if="row.split">
          <span>{{ labels.paid }} {{ format(row.split.paid) }}</span>
          <span>{{ labels.free }} {{ format(row.split.free) }}</span>
        </dd>
      </div>
    </dl>
  </details>
</template>

<style scoped>
.wallet { margin-bottom: 16px; border: 1px solid #68543b; border-radius: 7px; background: #161411 }
summary { padding: 8px 12px; color: #ecc887; font-weight: 600; cursor: pointer }
p { padding: 0 12px 6px }
dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 205px), 1fr)); gap: 0 18px; padding: 0 12px 8px }
dl > div { border-top: 1px solid #514432; padding: 8px 0; overflow-wrap: anywhere }
dd { font-variant-numeric: tabular-nums; color: #f5ead7; font-size: 16px; margin: 0 }
.split { display: flex; gap: 0 12px; flex-wrap: wrap; font-size: 13px; color: #ccbeaa }
</style>
