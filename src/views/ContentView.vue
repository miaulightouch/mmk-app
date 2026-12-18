<script setup lang="ts">
import { useRestock } from './useRestock'
import {create} from '@bufbuild/protobuf'
import { useSettingsStore } from '../stores/settings'
import { lookupRecipes, recipeKey, type RecipeNames } from './recipeNames'
import PartTimeBoard from './PartTimeBoard.vue'
import { progressText } from './progressText'
import { contentText } from './contentText'
import {computed,onBeforeUnmount,ref,shallowRef,watch} from 'vue'
import CombatShell from '../combat/CombatShell.vue'
import {useCoreStore} from '../stores/core'
import {queryContent} from '../core/content'
import {CaptureState, ContentQuerySchema, ContentStatus, Region, NameKind, PageKind, RecipeItemKind, type ContentEntry, type RecipeItem} from '../proto/gen/mmk_pb'
const core=useCoreStore()
const settings = useSettingsStore()
const t = computed(() => contentText[settings.locale])
const separator = computed(() => settings.locale === 'en' ? ', ' : '、')
type Message = (typeof contentText)['en']
const status = ref<(s: Message) => string>(s => s.hint)
const failures: Partial<Record<ContentStatus, keyof Message>> = {
  [ContentStatus.MISSING]: 'noData',
  [ContentStatus.UNTRANSLATED]: 'untranslated',
  [ContentStatus.UNREADABLE]: 'unreadable',
  [ContentStatus.NOT_READY]: 'notReady',
  [ContentStatus.STALE]: 'stale',
  [ContentStatus.TOO_LARGE]: 'tooLarge',
  [ContentStatus.BUSY]: 'busy',
}
const kinds = [[NameKind.SKILL,'skill'],[NameKind.COMBAT_JOB,'job'],[NameKind.MONSTER,'monster'],[NameKind.COMPANION,'companion'],[NameKind.ZONE,'zone'],[NameKind.NPC,'npc']] as const
const pages = [[PageKind.ABYSS_SCHEDULE,'abyss'],[PageKind.RAID_SCHEDULE,'raid'],[PageKind.CRAFTING_RECIPE,'crafting'],[PageKind.PROCESSING_RECIPE,'processing'],[PageKind.SHOP_PRODUCT,'shop']] as const
const kind=ref<NameKind>(NameKind.SKILL), key=ref(''), png=ref(''), rows=ref<ContentEntry[]>([]), next=ref(''), page=ref<PageKind>()
const { restock, basis } = useRestock(() => page.value === PageKind.SHOP_PRODUCT)
const shopText = computed(() => progressText[settings.locale])
const current=()=>[core.combatFacts.processGeneration,core.status?.state!==CaptureState.IDLE && core.combatFacts.acceptsProcess(core.combatFacts.processGeneration)?core.combatFacts.sourceGeneration:0n] as const
const names = shallowRef<RecipeNames>(new Map())
let serial=0
let refresh: ReturnType<typeof setTimeout> | undefined
function clear(){
  clearTimeout(refresh)
  names.value = new Map()
  serial++;status.value=s=>s.hint;rows.value=[];png.value='';next.value='';page.value=undefined
}
onBeforeUnmount(clear)
watch([()=>current()[0],()=>current()[1],()=>core.region,kind,key],clear)
function describe(item: RecipeItem) {
  const label = t.value
  const code = '#' + item.key
  const amount = ' × ' + (item.quantity ?? '—')
  if (item.kind !== RecipeItemKind.ITEM && item.kind !== RecipeItemKind.EQUIPMENT) {
    const type = item.kind === RecipeItemKind.TOOL ? label.tool
      : item.kind === RecipeItemKind.QUEST_ITEM ? label.questItem : label.unknown
    return type + ' ' + code + ' (' + label.unsupported + ')' + amount
  }
  const result = names.value.get(recipeKey(item))
  const name = result?.text?.trim()
  const title = name ? name + ' ' + code : code
  if (result?.status === ContentStatus.OK && name) return title + amount
  const status = result?.status
  const reason = status === ContentStatus.MISSING ? 'missing'
    : status === undefined ? 'unavailable' : failures[status] ?? 'unknown'
  return title + ' (' + label[reason] + ')' + amount
}
const date=(s:bigint)=>new Date(Number(s)*1000).toLocaleString(settings.locale)
async function load(p?:PageKind,cursor='',background=false){
 if(!background) clear()
 let shouldRefresh = background
 const id=serial
 page.value=p
 const region=Region[core.region], sourceGeneration=current()[1]
 if(!sourceGeneration){status.value=s=>s.noSource;return}
 const item={kind:kind.value,key:key.value.trim()}
 if(!background) status.value=s=>s.loading
 try{
 const r=await queryContent(create(ContentQuerySchema,{region,sourceGeneration,body:p?
 {case:'page',value:{kind:p,limit:25,cursor}}:{case:'names',value:{keys:[item]}}}),current)
 if(id!==serial)return
 if (r.status !== ContentStatus.OK) {
   if (background && r.status === ContentStatus.BUSY) return
   shouldRefresh = r.status === ContentStatus.NOT_READY
   rows.value=[];next.value=''
   const reason = failures[r.status] ?? 'unavailable'
   status.value = s => s[reason]
   return
 }
 if(r.body.case==='page'){
 shouldRefresh = true
 const { items, nextCursor } = r.body.value
 const resolved = await lookupRecipes(items, region, sourceGeneration, r.revision, current, () => id !== serial)
 if (id !== serial) return
 names.value = resolved
 rows.value=items;next.value=nextCursor
 status.value=s=>rows.value.length+' '+s.summary
 }else if(r.body.case==='names'){
 const n=r.body.value.items[0]
 status.value = s => {
   if (n?.status === ContentStatus.OK && n.text) return n.text
   const reason = n?.status === ContentStatus.MISSING ? 'missing' : n && failures[n.status]
   return (n?.text || '#' + item.key) + ' · ' + s[reason ?? 'unknown']
 }
 if(item.kind===NameKind.COMBAT_JOB){
 const icon=await queryContent(create(ContentQuerySchema,{region,sourceGeneration,body:{case:'icon',value:item}}),current).catch(() => null)
 if(id===serial && icon?.body.case==='png')png.value='data:image/png;base64,'+btoa(String.fromCharCode(...icon.body.value))
 }
 }
 }catch{if(id===serial)status.value=s=>s.retry}
 finally {
   if (id === serial && p !== undefined && shouldRefresh) {
     refresh = setTimeout(() => void load(p, cursor, true), 30_000)
   }
 }
}
</script>
<template>
<CombatShell>
<section class="lookup">
<h2>{{ t.title }} · {{ core.region }}</h2>
<form @submit.prevent="load()">
<select v-model="kind" :aria-label="t.kind"><option v-for="[v,label] in kinds" :key="v" :value="v">{{t[label]}}</option></select>
<input v-model="key" required :aria-label="t.code" :placeholder="t.enter" pattern="[0-9]+">
<button>{{ t.lookup }}</button>
</form>
<div class="tabs"><button v-for="[p,label] in pages" :key="p" :aria-pressed="page===p" @click="load(p)">{{t[label]}}</button>
<button :aria-pressed="page===PageKind.PART_TIME_JOB" @click="clear(); page=PageKind.PART_TIME_JOB">{{ progressText[settings.locale].jobs }}</button>
</div>
<PartTimeBoard v-if="page===PageKind.PART_TIME_JOB && current()[1]" :region="Region[core.region]" :source="current()[1]" />
<p v-else role="status"><img v-if="png" :src="png" :alt="t.icon">{{ current()[1] ? status(t) : t.noSource }}</p>
<p v-if="page===PageKind.SHOP_PRODUCT && rows.length">{{ shopText.restockNote }} {{ basis }}</p>
<article v-for="({body}, i) in rows" :key="i">
<template v-if="body.case==='abyssSchedule'||body.case==='raidSchedule'">
<b>#{{body.value.key}}</b> {{date(body.value.startUnixSeconds)}} – {{date(body.value.endUnixSeconds)}} · {{ t.group }} {{body.value.groupKeys.join(separator)}}
</template>
<template v-else-if="body.case==='shopProduct'">
<b>#{{body.value.key}}</b> {{t.tab}} #{{body.value.tabKey}} · {{body.value.rewardKind}} {{body.value.rewardParameter}}
 · {{t.amount}} {{body.value.rewardAmountInput}} · {{t.price}} {{body.value.basePrice}} ({{t.currency}} #{{body.value.currencyKey}})
<div>{{ shopText.nextRestock }} · {{ restock(body.value) }}</div>
<div v-for="[label, conditions] in [[t.display,body.value.displayRequirements],[t.purchase,body.value.purchaseRequirements]] as const" :key="label">
<span v-if="conditions.length">{{label}} · {{conditions.map(c=>c.kind+'('+c.parameters.join(separator)+')').join(separator)}}</span>
</div>
</template>
<template v-else-if="body.case==='craftingRecipe'||body.case==='processingRecipe'">
<b>#{{body.value.key}}</b> {{body.value.materials.map(describe).join(separator)}} → {{body.case==='craftingRecipe'?body.value.products.map(describe).join(separator):body.value.product?describe(body.value.product):'—'}}
<div v-if="body.case==='craftingRecipe' && body.value.additionalReward">{{ t.reward }} · {{ describe(body.value.additionalReward) }}</div>
</template>
</article>
<button v-if="next" @click="load(page,next)">{{ t.next }}</button>
</section>
</CombatShell>
</template>
<style scoped>
.lookup{padding:1rem;max-width:980px;margin:auto}
h2,b{color:#facc15}b{padding-right:1rem}
form,.tabs,p{display:flex;align-items:center;gap:.6rem;flex-wrap:wrap;margin:1rem 0}
select,input,button{border:1px solid #57534e;background:#292524;color:#fafaf9;padding:.5rem .8rem;border-radius:6px}
button:hover,button[aria-pressed=true]{border-color:#facc15;color:#facc15}
article{overflow-wrap:anywhere;padding:.7rem;border-bottom:1px solid #44403c}
</style>
