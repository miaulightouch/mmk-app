<script setup lang="ts">
import {create} from '@bufbuild/protobuf'
import {ref,watch} from 'vue'
import CombatShell from '../combat/CombatShell.vue'
import {useCoreStore} from '../stores/core'
import {queryContent} from '../core/content'
import {CaptureState, ContentQuerySchema, ContentStatus, Region, NameKind, PageKind, type ContentEntry, type RecipeItem} from '../proto/gen/mmk_pb'
const core=useCoreStore()
const kinds = [[NameKind.SKILL,'技能'],[NameKind.COMBAT_JOB,'職業'],[NameKind.MONSTER,'怪物'],[NameKind.COMPANION,'同伴'],[NameKind.ZONE,'區域'],[NameKind.NPC,'NPC']] as const
const pages = [[PageKind.ABYSS_SCHEDULE,'深淵'],[PageKind.RAID_SCHEDULE,'團本'],[PageKind.CRAFTING_RECIPE,'製作'],[PageKind.PROCESSING_RECIPE,'加工']] as const
const kind=ref<NameKind>(NameKind.SKILL), key=ref(''), status=ref(''), png=ref(''), rows=ref<ContentEntry[]>([]), next=ref(''), page=ref<PageKind>()
const current=()=>[core.combatFacts.processGeneration,core.status?.state!==CaptureState.IDLE && core.combatFacts.acceptsProcess(core.combatFacts.processGeneration)?core.combatFacts.sourceGeneration:0n] as const
let serial=0
function clear(){
  serial++;status.value='';rows.value=[];png.value='';next.value='';page.value=undefined
}
watch([()=>current()[0],()=>current()[1],()=>core.region,kind,key],clear)
const describe=(v:RecipeItem)=>'#'+v.key+' × '+(v.quantity ?? '—')
const date=(s:bigint)=>new Date(Number(s)*1000).toLocaleString()
async function load(p?:PageKind,cursor=''){
 clear()
 const id=serial
 page.value=p
 const region=Region[core.region], sourceGeneration=current()[1]
 if(!sourceGeneration){status.value='請先啟動擷取或選取錄檔';return}
 const item={kind:kind.value,key:key.value.trim()}
 status.value='讀取本機資料中…'
 try{
 const r=await queryContent(create(ContentQuerySchema,{region,sourceGeneration,body:p?
 {case:'page',value:{kind:p,limit:25,cursor}}:{case:'names',value:{keys:[item]}}}),current)
 if(id!==serial)return
 if(r.status!==ContentStatus.OK){status.value=r.status===ContentStatus.UNREADABLE?'無法讀取，請確認遊戲安裝路徑與版本':'資料無法取得 · '+ContentStatus[r.status];return}
 if(r.body.case==='page'){
 rows.value=r.body.value.items;next.value=r.body.value.nextCursor
 status.value=rows.value.length+' 筆 · 本機靜態資料，未核對角色資格及開放狀態'
 }else if(r.body.case==='names'){
 const n=r.body.value.items[0]
 status.value=n?.text || '#'+item.key+' · '+(n?.status===ContentStatus.UNTRANSLATED?'缺少譯文':n?.status===ContentStatus.MISSING?'查無名稱':'名稱未知')
 if(item.kind===NameKind.COMBAT_JOB){
 const icon=await queryContent(create(ContentQuerySchema,{region,sourceGeneration,body:{case:'icon',value:item}}),current)
 if(id===serial && icon.body.case==='png')png.value='data:image/png;base64,'+btoa(String.fromCharCode(...icon.body.value))
 }
 }
 }catch{if(id===serial)status.value='請確認來源與區域，再試一次'}
}
</script>
<template>
<CombatShell>
<section class="lookup">
<h2>本機資料 · {{ core.region }}</h2>
<form @submit.prevent="load()">
<select v-model="kind" aria-label="名稱類型"><option v-for="[v,label] in kinds" :key="v" :value="v">{{label}}</option></select>
<input v-model="key" required aria-label="代號" placeholder="輸入代號" pattern="[0-9]+">
<button>查詢名稱</button>
</form>
<div class="tabs"><button v-for="[p,label] in pages" :key="p" :aria-pressed="page===p" @click="load(p)">{{label}}</button></div>
<p role="status"><img v-if="png" :src="png" alt="職業圖示">{{status || '選擇類別查看時程和配方，或輸入代號查名稱。'}}</p>
<article v-for="({body}, i) in rows" :key="i">
<template v-if="body.case==='abyssSchedule'||body.case==='raidSchedule'">
<b>#{{body.value.key}}</b> {{date(body.value.startUnixSeconds)}} – {{date(body.value.endUnixSeconds)}} · 群組 {{body.value.groupKeys.join('、')}}
</template>
<template v-else-if="body.case==='craftingRecipe'||body.case==='processingRecipe'">
<b>#{{body.value.key}}</b> {{body.value.materials.map(describe).join('、')}} → {{body.case==='craftingRecipe'?body.value.products.map(describe).join('、'):body.value.product?describe(body.value.product):'—'}}
</template>
</article>
<button v-if="next" @click="load(page,next)">下一頁</button>
</section>
</CombatShell>
</template>
<style scoped>
.lookup{padding:1rem;max-width:980px;margin:auto}
h2,b{color:#facc15}b{padding-right:1rem}
form,.tabs,p{display:flex;align-items:center;gap:.6rem;flex-wrap:wrap;margin:1rem 0}
select,input,button{border:1px solid #57534e;background:#292524;color:#fafaf9;padding:.5rem .8rem;border-radius:6px}
button:hover,button[aria-pressed=true]{border-color:#facc15;color:#facc15}
article{padding:.7rem;border-bottom:1px solid #44403c}
</style>
