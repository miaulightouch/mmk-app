<script setup lang="ts">
import {computed,ref} from 'vue'
import type { PersonalProgress, PersonalProgress_Entry } from '../proto/gen/mmk_pb'
const props=defineProps<{progress:PersonalProgress}>()
const groups = [
  ['daily','每日','進度','','獎勵',''],
  ['weekly','每週','進度','','獎勵',''],
  ['quests','任務日誌','步驟索引','堆疊','獎勵','到期'],
  ['abyss','深淵','週期通關','總通關','競速獎勵','週期最近進入'],
  ['seasons','深淵賽季','週期領獎','','','週期切換'],
  ['raids','團本','排程領獎','總通關','',''],
  ['memberships','會員','','','','到期'],
  ['shops','商店','補貨前購買數','','','最後購買'],
  ['work','加工','設施代碼','所需時間（ticks）','','佇列開始'],
  ['guildMissions','公會任務','進度','','獎勵','']
] as const
const selected=ref(0)
const remaining=ref(false)
const filter=ref('')
const group=computed(()=>groups[selected.value] ?? groups[0])
const rows=computed(()=>props.progress[group.value[0]].filter((x:PersonalProgress_Entry)=>
  (!group.value[4] || !remaining.value || x.claimed!==true) && String(x.key).includes(filter.value.trim())))
const date=new Intl.DateTimeFormat('zh-TW',{year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false})
function time(ms?:bigint){return ms && ms>=946684800000n && ms<4102444800000n ? date.format(Number(ms)) : '—'}
</script>
<template>
<section>
  <h3>進度快照</h3>
  <p>僅顯示本人快照當時的資料。時間按本機時區顯示，空白不代表已完成。</p>
  <p>次元洞剩餘次數　今日 {{progress.todayLeft ?? '—'}} ／ 合計 {{progress.totalLeft ?? '—'}}　·　公會名單 {{progress.guildSize ?? '—'}} 人</p>
  <p>下次重置　角色 {{time(progress.dailyReset)}}　帳號 {{time(progress.accountReset)}}　兼職週期 {{time(progress.jobReset)}}</p>
  <nav>
    <button v-for="(g,i) in groups" :key="g[0]" :aria-pressed="selected===i" @click="selected=i; filter=''; remaining=false">{{g[1]}} {{progress[g[0]].length}}</button>
  </nav>
  <div class="filters">
    <input v-model="filter" type="search" aria-label="篩選代號" placeholder="篩選代號">
    <label v-if="group[4]"><input type="checkbox" v-model="remaining"> 隱藏已領</label>
    <span>{{rows.length}} 筆</span>
  </div>
  <div class="scroll" :key="selected">
    <table v-if="rows.length">
      <thead><tr><th>代號</th><template v-for="label in group.slice(2)" :key="label"><th v-if="label">{{label}}</th></template></tr></thead>
      <tbody><tr v-for="(x,i) in rows" :key="i">
        <td>{{x.key}}</td><td v-if="group[2]">{{x.count ?? '—'}}</td><td v-if="group[3]">{{x.other ?? '—'}}</td>
        <td v-if="group[4]">{{x.claimed==null?'—':x.claimed?'已領':'未領'}}</td>
        <td v-if="group[5]">{{time(x.timeRaw)}}</td>
      </tr></tbody>
    </table>
    <p v-else>沒有符合的紀錄</p>
  </div>
</section>
</template>
<style scoped>
section{margin-bottom:24px;border-bottom:1px solid #534433;padding-bottom:20px;font-size:14px}
h3{color:#ecc887;font-size:18px}p{color:#ccbeaa;margin:8px 0}
nav,.filters{display:flex;flex-wrap:wrap;gap:6px;align-items:center;margin:12px 0}
button,input[type=search]{padding:5px 9px;border:1px solid #665334;border-radius:6px;color:#f5ead7;background:#211d18}
button{cursor:pointer}button[aria-pressed=true]{background:#efca84;color:#17130d}
.scroll{max-height:310px;overflow:auto}table{width:100%;text-align:left;font-variant-numeric:tabular-nums;white-space:nowrap}
td,th{padding:6px 9px;border-bottom:1px solid #423727}th{position:sticky;top:0;background:#362c1f;color:#efca84}
</style>
