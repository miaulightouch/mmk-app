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
