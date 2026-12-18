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
let expiry: number | undefined
function clearReminders() { visibility++; clearTimeout(expiry); reminders.value = [] }
function clearRestock() {
  clearTimeout(expiry)
  reminders.value = reminders.value.filter(kind => kind !== 'restock')
}
// Invalidate both phases of a poll when the underlying player or visit
// changes. A restock-only preference or selection still affects just that row.
watch([() => core.playerSession, () => core.character.personalVisit], clearReminders, { flush: 'sync' })
watch(() => core.restock.sequence, clearRestock, { flush: 'sync' })
// A native check may have completed before the save. Even a brief change
// invalidates that result. The next check uses the current native settings.
let delivery = 0
watch(() => settings.committed?.values.desktop, (next, prev) => {
  if (!next || !prev) return
  if (next.inApp !== prev.inApp || next.quiet !== prev.quiet ||
    (next.quiet && (next.start !== prev.start || next.end !== prev.end))) {
    delivery++
    clearRestock()
  }
}, { flush: 'sync' })
// Let the player review current channels after a remote change. The settings
// store rebases local edits and must finish any in-flight write first.
let reviewedPolicy = 0
watch([() => core.restock.policy, () => settings.writing], ([policy, writing]) => {
  if (!writing && policy > reviewedPolicy) {
    reviewedPolicy = policy
    void settings.reload()
  }
})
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
    const policyAtPoll = delivery
    const sequence = core.restock.sequence
    const notices = await invoke<Reminder[]>('active_reminders').catch((): Reminder[] => [])
    if (!stopped && visible === visibility && !document.hidden) {
      // Do not hold up the other categories while a shop check is in flight.
      const retained = reminders.value.includes('restock')
      reminders.value = notices.filter(kind => kind !== 'restock' || retained)
    }
    const until = await core.restock.check(sequence)
    if (!stopped && visible === visibility && !document.hidden) {
      const left = (until ?? 0) - Date.now()
      const active = left > 0 && left <= 10000 && policyAtPoll === delivery && sequence === core.restock.sequence
      clearTimeout(expiry)
      reminders.value = notices.filter(kind => kind !== 'restock' || active)
      if (active) expiry = window.setTimeout(clearRestock, left)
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
  clearTimeout(expiry)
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
