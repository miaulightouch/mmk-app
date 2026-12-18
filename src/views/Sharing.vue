<script setup lang="ts">
import { invoke } from '@tauri-apps/api/core'
import { useSettingsStore } from '../stores/settings'
import { sharingText } from './sharingText'
import { onMounted,onUnmounted,computed,ref } from 'vue'
const settings = useSettingsStore()
const t = computed(() => sharingText[settings.locale])
const failures = ['invalidAddress', 'invalidCertificate', 'keyFailed', 'listenFailed', 'cancelled'] as const
const error = ref<typeof failures[number] | 'failed'>()
const address=ref('127.0.0.1:8910'), host=ref(''),cert=ref(''),key=ref(''),admin=ref(false)
const site=ref<{url:string,qr:string,admin:boolean}|null>(null)
const usesHttp = computed(() => site.value
  ? site.value.url.startsWith('http://')
  : !cert.value && !key.value)
const show=ref(false)
async function refresh(){const next=await invoke<typeof site.value>('remote_info'); if(next?.url!==site.value?.url)show.value=false;site.value=next}
let poll:number
onMounted(()=>{void refresh().catch(()=>{});poll=window.setInterval(()=>void refresh().catch(()=>{}),4000)})
onUnmounted(()=>clearInterval(poll))
async function toggle(){
 error.value=undefined;show.value=false
 try{
 await invoke('remote_configure',{options:site.value?null:{address:address.value,host:host.value,cert:cert.value,key:key.value,admin:admin.value}})
 await refresh()
 }catch(e){error.value=failures.find(key => key === e) ?? 'failed'}
}
</script>
<template>
<section class="sharing">
<h2>{{ t.title }}</h2>
<template v-if="!site">
<p>{{ t.addressHint }}</p>
<label>{{ t.address }} <input v-model="address"></label>
<label>{{ t.host }}<input v-model="host"></label>
<details><summary>{{ t.https }}</summary>
<input v-model="cert" :placeholder="t.cert" :aria-label="t.cert"><input v-model="key" :placeholder="t.key" :aria-label="t.key">
</details>
<label><input type="checkbox" v-model="admin">{{ t.allow }}</label>
</template>
<p>{{ t.warning }}</p>
<p>{{ t.playback }}</p>
<p v-if="usesHttp" class="http-warning">{{ t.httpWarning }}</p>
<button type="button" @click="toggle">{{site?t.stop:t.start}}</button>
<template v-if="site">
<span>{{site.admin?t.admin:t.viewer}}</span>
<button type="button" @click="show=!show">{{show?t.hide:t.show}}</button>
<div v-if="show"><input readonly :aria-label="t.link" :value="site.url" @focus="($event.target as HTMLInputElement).select()"><img :alt="t.qr" :src="'data:image/svg+xml;charset=utf-8,'+encodeURIComponent(site.qr)"></div>
</template>
<p role="alert" v-if="error">{{t[error]}}</p>
</section>
</template>
<style scoped>
.sharing{padding:12px;display:grid;gap:9px;font-size:13px;background:#211e1b;color:#eee}
.http-warning{color:#ffd564}
input,button{background:#393531;color:#ffd564;padding:6px;border-radius:4px}
input:not([type=checkbox]){width:100%;box-sizing:border-box}
img{width:min(280px,100%);margin:auto}
</style>
