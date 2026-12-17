import { invoke as native } from '@tauri-apps/api/core'
import { ref } from 'vue'

const token = new URLSearchParams(globalThis.location?.search).get('token') || ''
export const remote = !!token && !('__TAURI_INTERNALS__' in window)
export const admin = ref(false)
export const connected = ref(false)
if (remote) history.replaceState(null, '', '/')

export async function invoke<T>(cmd:string,args?:Record<string,unknown>):Promise<T>{
  if (!remote) return args?native<T>(cmd,args):native<T>(cmd)
  const response=await fetch('/api',{method:'POST',headers:{Authorization:'Bearer '+token,'Content-Type':'application/json'},body:JSON.stringify({...args,cmd}),referrerPolicy:'no-referrer',cache:'no-store',signal:AbortSignal.timeout(8000)})
  if(!response.ok) throw response.status===409?'stale':'unavailable'
  return response.json()
}

export function serialize(data: unknown) {
 return JSON.stringify(data,(k,v)=>typeof v==='bigint'?{$big:String(v)}: ['account','roster','zones'].includes(k)?undefined:v)
}
export function deserialize(data:string){
 return JSON.parse(data,(_,v)=>v && typeof v==='object' && typeof v.$big==='string'?BigInt(v.$big):v)
}
export async function awake(){
 try {await navigator.wakeLock.request('screen')} catch {alert('常亮需要支援 Wake Lock 的安全連線')}
}

