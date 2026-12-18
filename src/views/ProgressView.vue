<script setup lang="ts">
import { usePurchaseLimits } from './usePurchaseLimits'
import {computed,ref,onUnmounted,watch} from 'vue'
import ProductTracking from './ProductTracking.vue'
import PlayerSearch from './PlayerSearch.vue'
import PersonalJobs from './PersonalJobs.vue'
import PartTimeBoard from './PartTimeBoard.vue'
import { useCoreStore } from '../stores/core'
import { useProgressCatalog } from './useProgressCatalog'
import type { PartTimeJob, PersonalProgress, PersonalProgress_Entry } from '../proto/gen/mmk_pb'
import { useSettingsStore } from '../stores/settings'
import { missionSnapshot, type MissionCycles } from '../core/missionCycles'
import { progressText, jobLabels } from './progressText'

const core = useCoreStore()
const settings = useSettingsStore()
const t = computed(() => progressText[settings.locale])
const props=defineProps<{progress:PersonalProgress,cycles?:MissionCycles,missionSourceMs?:bigint,updatedMissions?:ReadonlySet<string>,sourceMs?:bigint,live?:boolean}>()
const now=ref(Date.now())
const liveMissions = computed(() => props.live || core.character.inventory?.liveCapture)
function observeMissionTime() {
  if (liveMissions.value) core.missionWallMs = Math.max(core.missionWallMs, Date.now())
}
watch([liveMissions, () => core.character.guildSession, () => core.combatFacts.sourceGeneration],
  observeMissionTime, { immediate: true })
const timer=setInterval(()=>{
  if(props.live) now.value=Date.now()
  observeMissionTime()
},1000)
onUnmounted(()=>clearInterval(timer))
function eta(ms?:bigint){
  const base=props.live?BigInt(now.value):props.sourceMs
  if(!ms||!base||time(ms)==='—')return '—'
  const sec=Number((ms-base+999n)/1000n)
  if(sec<=0)return questTab.value || selected.value === 'personal' ? t.value.expired : t.value.due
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
    ['shops', s.shops, s.purchases, s.limit, s.cycle, s.purchase],
    ['work', s.work, s.facility, s.ticks, '', s.start],
    ['guildMissions', s.guildMissions, s.progress, '', s.reward, ''],
  ] as const
})
const selected=ref<number | 'jobs' | 'tracking' | 'personal'>(0)
const showJobs = computed(() => selected.value === 'jobs')
const remaining=ref(false)
const filter=ref('')
watch(() => core.playerSession, () => { filter.value = '' })
const group=computed(()=>groups.value[typeof selected.value === 'number' ? selected.value : 0] ?? groups.value[0])
const { lookup: mission, loading, retry } = useProgressCatalog('dailyMission', () => true)
const questTab = computed(() => group.value[0] === 'quests')
const personal = computed(() => selected.value === 'personal')
const { definitions: board, loading: jobsLoading, retry: retryJobs } = useProgressCatalog(
  'partTimeJob', () => (questTab.value || personal.value) && props.progress.questsReady)
const jobs = computed(() => {
  const result = new Map<number, PartTimeJob>()
  for (const job of board.value.values()) {
    if (!job.partTimeId || result.has(job.partTimeId)) return new Map<number, PartTimeJob>()
    result.set(job.partTimeId, job)
  }
  return result
})
function jobFor(entry: PersonalProgress_Entry) {
  if (!props.progress.questsReady || !entry.partTimeId || entry.questInstance === undefined) return
  const job = jobs.value.get(entry.partTimeId)
  return job && jobLabels(t.value, job)
}
const shopTab = computed(() => group.value[0] === 'shops')
const { restock, cycle, basis, limit, remainingPurchases } = usePurchaseLimits(() => shopTab.value)
const { lookup: shop, loading: shopLoading, retry: shopRetry } = useProgressCatalog('shopProduct',
  () => shopTab.value && props.progress.shops.length > 0)
const missingShop = computed(() => shopTab.value && props.progress.shops.some(x => !shop(x.key)))
const cycles = computed(() => props.cycles ?? missionSnapshot(props.sourceMs ?? 0n, props.progress))
function expired(deadline: bigint) {
  const sourceMs = props.missionSourceMs ?? props.sourceMs ?? 0n
  return deadline <= sourceMs || (liveMissions.value && deadline <= BigInt(core.missionWallMs))
}
function state(period: 'daily' | 'weekly') {
  const { state, deadline } = cycles.value[period]
  return deadline !== undefined && expired(deadline) ? 'expired' : state
}
const jobReset = computed(() => {
  const at = props.progress.jobReset
  const date = time(at)
  if (at === undefined || date === '—') return '—'
  const source = props.missionSourceMs ?? props.sourceMs
  if (source === undefined || source < 946684800000n || source >= 4102444800000n)
    return date + ' (' + t.value.unknown + ')'
  return expired(at) ? date + ' (' + t.value.expired + ')' : date
})
function unavailable(period: string) {
  if (period !== 'daily' && period !== 'weekly') return false
  const status = state(period)
  return status === 'expired' || status === 'waiting' || (status === 'unknown' && !props.progress[period].length)
}
function resetTime(period: 'daily' | 'weekly', at?: bigint) {
  const status = state(period)
  if (status === 'unknown') return '—'
  return status === 'expired' ? time(at) + ' (' + t.value.expired + ')' : time(at)
}
const missionTab = computed(() => {
  const period = group.value[0]
  return period === 'daily' || period === 'weekly' ? state(period) : undefined
})
const waiting = computed(() => unavailable(group.value[0]))
const excludeMembers = ref(false)
const incomplete = computed(() => missionTab.value && !waiting.value && props.progress[group.value[0]].some(x => !mission(x.key)))
const rows = computed(() => {
  if (waiting.value) return []
  const search = filter.value.trim().toLocaleLowerCase()
  return props.progress[group.value[0]].flatMap(x => {
    if (!shopTab.value && group.value[4] && remaining.value && x.claimed) return []
    const definition = missionTab.value ? mission(x.key) : undefined
    if (excludeMembers.value && definition?.membersOnly) return []
    const product = shopTab.value ? shop(x.key) : undefined
    const job = questTab.value ? jobFor(x) : undefined
    const fields = [String(x.key), job?.key, job?.objective, job?.category, job?.difficulty, product?.key, product?.rewardName, product?.rewardParameter, product?.rewardKind, definition?.key, definition?.title, definition?.objective]
    if (!fields.some(field => field?.toLocaleLowerCase().includes(search))) return []
    return [{ x, definition, product, job }]
  })
})
const placeholder = computed(() => shopTab.value ? t.value.shopFilter : missionTab.value ? t.value.missionFilter : t.value.filter)
const date=computed(()=>new Intl.DateTimeFormat(settings.locale,{year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false}))
function time(ms?:bigint){return ms && ms>=946684800000n && ms<4102444800000n ? date.value.format(Number(ms)) : '—'}
</script>
<template>
<section>
  <h3>{{ t.title }}</h3>
  <p>{{ t.note }}</p>
  <p>{{ t.rift }} · {{ t.today }} {{progress.todayLeft ?? '—'}} / {{ t.total }} {{progress.totalLeft ?? '—'}} · {{ t.guildSize }} {{progress.guildSize ?? '—'}}</p>
  <p>{{ t.reset }} · {{ t.character }} {{resetTime('daily', progress.dailyReset)}}　{{ t.account }} {{resetTime('weekly', progress.accountReset)}}　{{ t.job }} {{ jobReset }}</p>
  <nav>
    <button v-for="(g,i) in groups" :key="g[0]" :aria-pressed="selected===i" @click="selected=i; filter=''; remaining=false">{{g[1]}} {{ unavailable(g[0]) ? '—' : progress[g[0]].length }}</button>
    <button data-tracking :aria-pressed="selected==='tracking'" @click="selected='tracking'">{{ t.tracking }}</button>
    <button data-my-jobs :aria-pressed="personal" @click="selected='personal'">{{ t.myJobs }}</button>
    <button data-jobs :aria-pressed="showJobs" @click="selected='jobs'">{{ t.jobs }}</button>
  </nav>
  <ProductTracking v-if="selected==='tracking'" :key="core.trackingSession" />
  <PersonalJobs v-else-if="personal" :key="core.playerSession"
    :progress="progress" :job-for="jobFor" :loading="jobsLoading" :available="jobs.size > 0"
    :time="time" :eta="eta" :updated="updatedMissions" @retry="retryJobs++" />
  <PartTimeBoard v-else-if="showJobs" :region="core.character.region" :source="core.combatFacts.sourceGeneration" />
  <template v-else>
  <p v-if="missionTab" :data-mission-state="missionTab" role="status">{{ t[`mission_${missionTab}`] }}</p>
  <div class="filters">
    <PlayerSearch :key="core.playerSession" v-model="filter" :label="placeholder" />
    <label v-if="!shopTab && group[4]"><input type="checkbox" v-model="remaining"> {{ t.hide }}</label>
    <label v-if="missionTab"><input type="checkbox" v-model="excludeMembers"> {{ t.excludeMembers }}</label>
    <span v-if="!waiting">{{ t.rows }} {{ rows.length }}</span>
  </div>
  <p v-if="group[0]==='work'">{{ t.estimate }} {{ live ? t.live : t.recorded }}</p>
  <p v-if="questTab">{{ progress.questsReady ? t.questNote : t.noQuestData }} {{ live ? t.live : t.recorded }}</p>
  <p v-if="incomplete && !loading">{{ t.missingMission }} <button @click="retry++">{{ t.retry }}</button></p>
  <p v-if="shopTab">{{ t.shopNote }} {{ t.restockNote }} {{ basis }}</p>
  <p v-if="shopLoading" role="status">{{ t.shopLoading }}</p>
  <p v-else-if="missingShop" role="status">{{ t.missingShop }} <button @click="shopRetry++">{{ t.retry }}</button></p>
  <div class="scroll" :key="selected">
    <table v-if="rows.length">
      <thead><tr><th>{{ shopTab ? t.product : missionTab ? t.mission : t.code }}</th><template v-for="(label,index) in group.slice(2)" :key="index"><th v-if="label">{{label}}</th></template><template v-if="group[0]==='work'"><th>{{ t.finish }}</th></template><th v-if="questTab || group[0]==='work'">{{ t.left }}</th><template v-if="shopTab"><th>{{ t.allowance }}</th><th>{{ t.nextRestock }}</th></template></tr></thead>
      <tbody><tr v-for="({ x, definition, product, job },i) in rows" :key="i">
        <td v-if="missionTab" class="mission">
          <template v-if="definition">
            <strong>{{ definition.title }}</strong>
            <span v-if="definition.membersOnly" class="members">{{ t.membersOnly }}</span>
            <div>{{ definition.objective }}</div>
          </template>
          <small>#{{ x.key }}</small>
          <span v-if="updatedMissions?.has(group[0] + '/' + x.key)" class="updated">{{ t.updated }}</span>
        </td>
        <td v-else-if="shopTab" class="mission product">
          <template v-if="product">
            <strong>{{ product.rewardName || product.rewardParameter }}</strong>
            <div v-if="product.rewardName">{{ product.rewardParameter }}</div>
            <small v-else>{{ t.noShopName }} · {{ product.rewardKind }}</small>
          </template>
          <small>#{{ x.key }}</small>
        </td>
        <td v-else :class="{ mission: job }">{{ x.key }}
          <div v-if="job" data-quest-job>{{ t.jobs }} · {{ job.key }} · {{ job.objective }}</div>
          <span v-if="questTab && updatedMissions?.has('quests/' + x.questInstance)" class="updated">{{ t.updated }}</span></td>
        <td v-if="group[2]">{{ x.count ?? '—' }}<template v-if="missionTab"> / {{ definition?.goal ?? '—' }}</template></td>
        <template v-if="shopTab"><td>{{ limit(product) }}</td><td>{{ cycle(product) }}</td></template>
        <td v-if="!shopTab && group[3]">{{x.other ?? '—'}}</td>
        <td v-if="!shopTab && group[4]">{{x.claimed==null?'—':x.claimed?t.claimed:t.unclaimed}}</td>
        <td v-if="group[5]">{{time(x.timeRaw)}}</td>
        <td v-if="shopTab" class="mission" data-purchase-limit>{{ remainingPurchases(product) }}</td>
        <td v-if="shopTab">{{ restock(product) }}</td>
      <template v-if="group[0]==='work'"><td>{{time(x.finishMs)}}</td></template><td v-if="questTab || group[0]==='work'">{{ eta(questTab ? x.timeRaw : x.finishMs) }}</td></tr></tbody>
    </table>
    <p v-else-if="!waiting">{{ t.empty }}</p>
  </div>
  </template>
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
.mission.product{min-width:9rem}
.mission[data-purchase-limit]{min-width:7rem;color:#efca84}
.mission small{color:#ccbeaa}
.members{display:inline-block;margin-inline-start:8px;color:#efca84;font-size:12px}
.updated{margin-inline-start:8px;color:#98e6cb;font-size:12px}
</style>
