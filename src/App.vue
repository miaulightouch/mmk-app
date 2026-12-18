<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'
import { RouterView, useRouter } from 'vue-router'
import { runAuto } from './core/stress'
import { useCoreStore } from './stores/core'
import { useSettingsStore } from './stores/settings'
import { sharingText } from './views/sharingText'
import { desktopText, type Reminder } from './settings/desktop'

// The core subscription lives as long as the app, not as long as a page.
import {CaptureState} from './proto/gen/mmk_pb'
import { invoke,admin,connected,remote,serialize,deserialize } from './remote'
import { useCombatStore } from './stores/combat'
import { screenWake } from './screenWake'
if (remote) watch(connected, online => { if (!online) screenWake.stop() })
const combat=useCombatStore()
const settings = useSettingsStore()
watch(() => settings.locale, locale => { document.documentElement.lang = locale }, { immediate: true })
void settings.init()

const core = useCoreStore()
const router = useRouter()
watch(() => core.mode, mode => {
  if (mode === 'stress') void runAuto(core, () => router.push('/diagnostics'))
})
const reminders = ref<Reminder[]>([])
function clearReminders() { reminders.value = [] }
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
   connected.value=true
   // Keep checking the share while a large replay is still loading.
   void combat.refresh()
  }else {
    const notices = await invoke<Reminder[]>('active_reminders').catch(() => [])
    reminders.value = document.hidden ? [] : notices
    const generation=await invoke<number>('remote_active')
    if (generation) await invoke('remote_publish',{generation,character:serialize({character:core.character,region:core.region,process:core.combatFacts.processGeneration,source:core.combatFacts.sourceGeneration,active:core.combatFacts.acceptsProcess(core.combatFacts.processGeneration) && core.status?.state!==CaptureState.IDLE})})
  }
 }catch{
  if(remote){connected.value=false;admin.value=false;core.character.reset()}
 }
 if(!stopped)poll=window.setTimeout(sync,1000)
}
onMounted(() => {
  if (!remote) {
    document.addEventListener('visibilitychange', clearReminders)
    void core.init()
  }
  void sync()
})
onUnmounted(() => {
  if (remote) screenWake.stop()
  stopped = true
  clearTimeout(poll)
  document.removeEventListener('visibilitychange', clearReminders)
  if (!remote) core.dispose()
})

</script>

<template>
  <aside v-if="!remote && reminders.length" role="status" class="work-notice">
    <div v-for="kind in reminders" :key="kind">{{ desktopText[settings.locale][`${kind}Notice`] }}</div>
  </aside>
  <RouterView v-if="!remote || connected" /><p v-else style="color:#ffc441;background:#181613;padding:2em">MMK · {{ sharingText[settings.locale].connecting }}</p>
</template>

<style scoped>
.work-notice {
  position: fixed; top: 1rem; right: 1rem; z-index: 100; pointer-events: none;
  max-width: min(28rem, 80vw);
  padding: 12px 16px; border: 1px solid #957648; border-radius: 8px;
  background: #211d18; color: #f5d59d; box-shadow: 0 4px 20px #0006;
}
</style>
