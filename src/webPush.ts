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
  const old = await pushManager.getSubscription()
  if (!enable) {
    if (old) {
      await invoke('push_update',{op:'remove',endpoint:old.endpoint})
      await old.unsubscribe()
    }
    return false
  }
  const applicationServerKey = await invoke<string>('push_key')
  if (old) await old.unsubscribe()
  const subscription = await pushManager.subscribe({userVisibleOnly:true,applicationServerKey})
  try {
    return await invoke<boolean>('push_update',{op:'add',endpoint:subscription.endpoint})
  } catch (error) {
    await subscription.unsubscribe()
    throw error
  }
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
