import { ref } from 'vue'
import { invoke } from './remote'

function supported(){
  return globalThis.isSecureContext && 'serviceWorker' in navigator &&
    'PushManager' in window && 'Notification' in window
}

export async function currentPush(){
  if (!supported()) return false
  const registration = await navigator.serviceWorker.getRegistration('/')
  const subscription = await registration?.pushManager.getSubscription()
  return subscription ? invoke<boolean>('push_update',{op:'status',endpoint:subscription.endpoint}) : false
}

export async function changePush(enable:boolean){
  if (!supported()) throw Error()
  if (enable && await Notification.requestPermission() !== 'granted') throw Error()
  await navigator.serviceWorker.register('/sw.js')
  const {pushManager} = await navigator.serviceWorker.ready
  const update = () => updateSubscription(pushManager, enable)
  return navigator.locks ? navigator.locks.request('mmk-push', update) : update()
}

async function updateSubscription(pushManager: PushManager, enable: boolean) {
  const old = await pushManager.getSubscription()
  if (!enable) {
    if (old) {
      await invoke('push_update',{op:'remove',endpoint:old.endpoint})
      await old.unsubscribe()
    }
    return false
  }
  // A second tab or a lost response can leave an active subscription.
  if (old && await invoke<boolean>('push_update',{op:'status',endpoint:old.endpoint})) return true
  const applicationServerKey = await invoke<string>('push_key')
  const previousKey = old?.options?.applicationServerKey
  const encoded = previousKey && btoa(String.fromCharCode(...new Uint8Array(previousKey)))
    .replaceAll('+','-').replaceAll('/','_').replace(/=+$/, '')
  // Only a confirmed key change requires rotating the browser subscription.
  const rotate = !!old && !!encoded && encoded !== applicationServerKey
  if (rotate && !await old.unsubscribe()) throw Error()
  const subscription = old && !rotate ? old :
    await pushManager.subscribe({userVisibleOnly:true,applicationServerKey})
  // An add timeout may mean the server committed. Keep the endpoint for retry.
  return invoke<boolean>('push_update',{op:'add',endpoint:subscription.endpoint})
}

// A route change can unmount the control while the browser permission prompt is open.
const subscribed = ref(false)
const busy = ref(false)
const error = ref(false)

async function run(change: boolean) {
  if (busy.value) return
  busy.value = true
  error.value = false
  try {
    subscribed.value = change ? await changePush(!subscribed.value) : await currentPush()
  } catch {
    error.value = true
    // Removal can succeed on the server before browser unsubscribe fails.
    subscribed.value = change ? await currentPush().catch(() => false) : false
  } finally {
    busy.value = false
  }
}

export const pushControls = {
  subscribed, busy, error,
  refresh: () => run(false),
  change: () => run(true),
}
