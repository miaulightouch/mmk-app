<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { screenWake } from '../screenWake'
import { sharingText } from './sharingText'
import type { Locale } from '../combat/i18n'
import { changePush, currentPush } from '../webPush'
const props=defineProps<{locale: Locale}>()
const t=computed(()=>sharingText[props.locale])
const {enabled,active,failed,toggle}=screenWake
const subscribed=ref(false)
const busy=ref(true)
const error=ref(false)
onMounted(async()=>{
  try { subscribed.value=await currentPush() }
  catch { error.value=true }
  finally { busy.value=false }
})
async function change(){
  busy.value=true
  error.value=false
  try { subscribed.value=await changePush(!subscribed.value) }
  catch { error.value=true }
  finally { busy.value=false }
}
</script>

<template>
  <div class="devices">
    <button class="awake" :aria-pressed="enabled" @click="toggle">{{ active ? '✓' : enabled ? '…' : '' }}{{ t.awake }}</button>
    <button :disabled="busy" :aria-pressed="subscribed" :title="t.pushHint" @click="change">{{ subscribed ? '✓' : '' }}{{ t.push }}</button>
    <aside v-if="failed || error" role="status">
      <div v-if="failed">{{ t.wakeFailed }} <button @click="failed=false">×</button></div>
      <div v-if="error">{{ t.pushHint }} <button @click="error=false">×</button></div>
    </aside>
  </div>
</template>
<style scoped>
.devices { display:flex; gap:.4rem; flex-wrap:wrap; font-size:.8rem }
button { cursor:pointer; color:inherit; background:transparent; border:0; padding:.25rem; white-space:nowrap }
button[aria-pressed=true] { color:#ffd879 }
aside { position:fixed; top:4rem; right:1rem; z-index:20; max-width:80%; padding:.75rem; background:#352817; color:#ffd879 }
</style>
