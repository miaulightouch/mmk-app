<script setup lang="ts">
import { onMounted, onUnmounted, watch } from 'vue'
import { RouterView, useRouter } from 'vue-router'
import { runAuto } from './core/stress'
import { useCoreStore } from './stores/core'
import { useSettingsStore } from './stores/settings'

// The core subscription lives as long as the app, not as long as a page.
import {CaptureState} from './proto/gen/mmk_pb'
import { invoke,admin,connected,remote,serialize,deserialize } from './remote'
import { useCombatStore } from './stores/combat'
const combat=useCombatStore()
const settings = useSettingsStore()
watch(() => settings.locale, locale => { document.documentElement.lang = locale }, { immediate: true })
void settings.init()

const core = useCoreStore()
const router = useRouter()
watch(() => core.mode, mode => {
  if (mode === 'stress') void runAuto(core, () => router.push('/diagnostics'))
})
let poll:number
let stopped=false
async function sync(){
 try {
  if(remote){
   const state=await invoke<{character:string|null,admin:boolean}>('snapshot')
   admin.value=state.admin
   core.character.reset()
   if(state.character) {
    const data=deserialize(state.character)
    core.region=data.region
    core.combatFacts.acceptSourceStarted(data.process,data.source)
    if (!data.active) core.combatFacts.resetRemote()
    Object.assign(core.character,data.character)
   }
   await combat.refresh()
   connected.value=true
  }else {
    const generation=await invoke<number>('remote_active')
    if (generation) await invoke('remote_publish',{generation,character:serialize({character:core.character,region:core.region,process:core.combatFacts.processGeneration,source:core.combatFacts.sourceGeneration,active:core.combatFacts.acceptsProcess(core.combatFacts.processGeneration) && core.status?.state!==CaptureState.IDLE})})
  }
 }catch{
  if(remote){connected.value=false;core.character.reset()}
 }
 if(!stopped)poll=window.setTimeout(sync,1000)
}
onMounted(()=>{if(!remote) void core.init();void sync()})
onUnmounted(()=>{stopped=true;clearTimeout(poll);if(!remote)core.dispose()})

</script>

<template>
  <RouterView v-if="!remote || connected" /><p v-else style="color:#ffc441;background:#181613;padding:2em">MMK · 正在連線，若已停止分享請重新取得連結</p>
</template>
