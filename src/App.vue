<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from 'vue'
import { RouterView, useRouter } from 'vue-router'
import { runAuto } from './core/stress'
import { useCoreStore } from './stores/core'
import { useSettingsStore } from './stores/settings'
import { sharingText } from './views/sharingText'
import { desktopText, type Reminder } from './settings/desktop'

// The core subscription lives as long as the app, not as long as a page.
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
let visibility = 0
function clearReminders() { visibility++; reminders.value = [] }
watch(() => core.restock.sequence, () => {
  reminders.value = reminders.value.filter(kind => kind !== 'restock')
}, { flush: 'sync' })
let poll:number
let stopped=false
async function sync(){
 try {
  if(remote){
   const state=await invoke<{character:string|null,admin:boolean}>('snapshot')
   admin.value=state.admin
   core.receiveCharacter(state.character ? deserialize(state.character) : null)
   connected.value=true
   // Keep checking the share while a large replay is still loading.
   void combat.refresh()
  }else {
    const visible = visibility
    const sequence = core.restock.sequence
    const notices = await invoke<Reminder[]>('active_reminders').catch((): Reminder[] => [])
    const current = await core.restock.check(sequence)
    if (!stopped && visible === visibility && !document.hidden) {
      reminders.value = notices.filter(kind => kind !== 'restock' || (current && sequence === core.restock.sequence))
    }
    const generation=await invoke<number>('remote_active')
    if (generation) await invoke('remote_publish',{generation,character:serialize(core.sharedCharacter())})
  }
 }catch{
  if(remote){connected.value=false;admin.value=false;core.receiveCharacter(null)}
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
