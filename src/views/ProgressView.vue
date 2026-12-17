<script setup lang="ts">
import {computed,ref,onUnmounted} from 'vue'
import { useMissionCatalog } from './useMissionCatalog'
import type { PersonalProgress } from '../proto/gen/mmk_pb'
import { useSettingsStore } from '../stores/settings'
import { progressText } from './progressText'

const settings = useSettingsStore()
const t = computed(() => progressText[settings.locale])
const props=defineProps<{progress:PersonalProgress,updatedMissions?:ReadonlySet<string>,sourceMs?:bigint,live?:boolean}>()
const now=ref(Date.now())
const timer=setInterval(()=>{if(props.live)now.value=Date.now()},1000)
onUnmounted(()=>clearInterval(timer))
function eta(ms?:bigint){
  const base=props.live?BigInt(now.value):props.sourceMs
  if(!ms||!base||time(ms)==='—')return '—'
  const sec=Number((ms-base+999n)/1000n)
  if(sec<=0)return t.value.due
  return Math.floor(sec/3600)+t.value.hours+' '+Math.floor(sec%3600/60)+t.value.minutes+' '+sec%60+t.value.seconds
}
const groups = computed(() => {
  const s = t.value
  return [
    ['daily', s.daily, s.progress, '', s.reward, ''],
    ['weekly', s.weekly, s.progress, '', s.reward, ''],
    ['quests', s.quests, s.step, s.stack, s.reward, s.expiry],
    ['abyss', s.abyss, s.clears, s.allClears, s.speed, s.entry],
    ['seasons', s.seasons, s.cycleRewards, '', '', s.change],
    ['raids', s.raids, s.scheduled, s.allClears, '', ''],
    ['memberships', s.memberships, '', '', '', s.expiry],
    ['shops', s.shops, s.purchases, '', '', s.purchase],
    ['work', s.work, s.facility, s.ticks, '', s.start],
    ['guildMissions', s.guildMissions, s.progress, '', s.reward, ''],
  ] as const
})
const selected=ref(0)
const remaining=ref(false)
const filter=ref('')
const group=computed(()=>groups.value[selected.value] ?? groups.value[0])
const { mission, loading, retry } = useMissionCatalog()
const missionTab = computed(() => group.value[0] === 'daily' || group.value[0] === 'weekly')
const excludeMembers = ref(false)
const incomplete = computed(() => missionTab.value && props.progress[group.value[0]].some(x => !mission(x.key)))
const rows = computed(() => {
  const search = filter.value.trim().toLocaleLowerCase()
  return props.progress[group.value[0]].flatMap(x => {
    if (group.value[4] && remaining.value && x.claimed) return []
    const definition = missionTab.value ? mission(x.key) : undefined
    if (excludeMembers.value && definition?.membersOnly) return []
    const fields = [String(x.key), definition?.key, definition?.title, definition?.objective]
    if (!fields.some(field => field?.toLocaleLowerCase().includes(search))) return []
    return [{ x, definition }]
  })
})
const date=computed(()=>new Intl.DateTimeFormat(settings.locale,{year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false}))
function time(ms?:bigint){return ms && ms>=946684800000n && ms<4102444800000n ? date.value.format(Number(ms)) : '—'}
</script>
<template>
<section>
  <h3>{{ t.title }}</h3>
  <p>{{ t.note }}</p>
  <p>{{ t.rift }} · {{ t.today }} {{progress.todayLeft ?? '—'}} / {{ t.total }} {{progress.totalLeft ?? '—'}} · {{ t.guildSize }} {{progress.guildSize ?? '—'}}</p>
  <p>{{ t.reset }} · {{ t.character }} {{time(progress.dailyReset)}}　{{ t.account }} {{time(progress.accountReset)}}　{{ t.job }} {{time(progress.jobReset)}}</p>
  <nav>
    <button v-for="(g,i) in groups" :key="g[0]" :aria-pressed="selected===i" @click="selected=i; filter=''; remaining=false">{{g[1]}} {{progress[g[0]].length}}</button>
  </nav>
  <div class="filters">
    <input v-model="filter" type="search" :aria-label="missionTab ? t.missionFilter : t.filter" :placeholder="missionTab ? t.missionFilter : t.filter">
    <label v-if="group[4]"><input type="checkbox" v-model="remaining"> {{ t.hide }}</label>
    <label v-if="missionTab"><input type="checkbox" v-model="excludeMembers"> {{ t.excludeMembers }}</label>
    <span>{{ t.rows }} {{ rows.length }}</span>
  </div>
  <p v-if="group[0]==='work'">{{ t.estimate }} {{ live ? t.live : t.recorded }}</p>
  <p v-if="incomplete && !loading">{{ t.missingMission }} <button @click="retry++">{{ t.retry }}</button></p>
  <div class="scroll" :key="selected">
    <table v-if="rows.length">
      <thead><tr><th>{{ missionTab ? t.mission : t.code }}</th><template v-for="(label,index) in group.slice(2)" :key="index"><th v-if="label">{{label}}</th></template><template v-if="group[0]==='work'"><th>{{ t.finish }}</th><th>{{ t.left }}</th></template></tr></thead>
      <tbody><tr v-for="({ x, definition },i) in rows" :key="i">
        <td v-if="missionTab" class="mission">
          <template v-if="definition">
            <strong>{{ definition.title }}</strong>
            <span v-if="definition.membersOnly" class="members">{{ t.membersOnly }}</span>
            <div>{{ definition.objective }}</div>
          </template>
          <small>#{{ x.key }}</small>
          <span v-if="updatedMissions?.has(group[0] + '/' + x.key)" class="updated">{{ t.updated }}</span>
        </td>
        <td v-else>{{ x.key }}</td>
        <td v-if="group[2]">{{ x.count ?? '—' }}<template v-if="missionTab"> / {{ definition?.goal ?? '—' }}</template></td>
        <td v-if="group[3]">{{x.other ?? '—'}}</td>
        <td v-if="group[4]">{{x.claimed==null?'—':x.claimed?t.claimed:t.unclaimed}}</td>
        <td v-if="group[5]">{{time(x.timeRaw)}}</td>
      <template v-if="group[0]==='work'"><td>{{time(x.finishMs)}}</td><td>{{eta(x.finishMs)}}</td></template></tr></tbody>
    </table>
    <p v-else>{{ t.empty }}</p>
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
.mission{white-space:normal;overflow-wrap:anywhere}
.mission small{color:#ccbeaa}
.members{display:inline-block;margin-inline-start:8px;color:#efca84;font-size:12px}
.updated{margin-inline-start:8px;color:#98e6cb;font-size:12px}
</style>
