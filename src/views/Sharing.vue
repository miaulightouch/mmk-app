<script setup lang="ts">
import { invoke } from '@tauri-apps/api/core'
import { onMounted,onUnmounted,ref } from 'vue'
const address=ref('127.0.0.1:8910'), host=ref(''),cert=ref(''),key=ref(''),admin=ref(false)
const site=ref<{url:string,qr:string,admin:boolean}|null>(null)
const error=ref(''),show=ref(false)
async function refresh(){const next=await invoke<typeof site.value>('remote_info'); if(next?.url!==site.value?.url)show.value=false;site.value=next}
let poll:number
onMounted(()=>{void refresh().catch(()=>{});poll=window.setInterval(()=>void refresh().catch(()=>{}),4000)})
onUnmounted(()=>clearInterval(poll))
async function toggle(){
 error.value='';show.value=false
 try{
 await invoke('remote_configure',{options:site.value?null:{address:address.value,host:host.value,cert:cert.value,key:key.value,admin:admin.value}})
 await refresh()
 }catch(e){error.value=String(e)}
}
</script>
<template>
<section class="sharing">
<h2>遠端檢視 · 本次啟動</h2>
<p>輸入此電腦的區網或 Tailscale IPv4 與埠號。127.0.0.1 僅限本機。持有連結者可查看戰鬥、角色及聊天。HTTP 明文傳輸，請僅在可信任網路使用。</p>
<template v-if="!site">
<label>監聽位置 <input v-model="address"></label>
<label>連結主機名（可省略）<input v-model="host"></label>
<details><summary>HTTPS 憑證</summary>
<input v-model="cert" placeholder="憑證鏈 PEM 路徑"><input v-model="key" placeholder="私鑰 PEM 路徑">
</details>
<label><input type="checkbox" v-model="admin">允許持有連結者變更設定</label>
</template>
<button type="button" @click="toggle">{{site?'停止分享並撤銷連結':'立即開始分享'}}</button>
<template v-if="site">
<span>{{site.admin?'管理員':'唯讀'}}</span>
<button type="button" @click="show=!show">{{show?'隱藏':'顯示連結與 QR Code'}}</button>
<div v-if="show"><input readonly :value="site.url" @focus="($event.target as HTMLInputElement).select()"><img alt="遠端連結 QR Code" :src="'data:image/svg+xml;charset=utf-8,'+encodeURIComponent(site.qr)"></div>
</template>
<p role="alert" v-if="error">{{error}}</p>
</section>
</template>
<style scoped>
.sharing{padding:12px;display:grid;gap:9px;font-size:13px;background:#211e1b;color:#eee}
input,button{background:#393531;color:#ffd564;padding:6px;border-radius:4px}
input:not([type=checkbox]){width:100%;box-sizing:border-box}
img{width:min(280px,100%);margin:auto}
</style>
