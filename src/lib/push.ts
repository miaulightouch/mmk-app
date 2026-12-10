// Web Push on this phone: the page subscribes through the browser's push service (the worker is public/sw.js) and
// tells the host (src-tauri/src/push.rs), which sends notices to it with the page closed. Only a page opened from
// another device uses it; the app's own window has the desktop's notifications.
import { ref } from 'vue'
import { api, readOnly } from '@/lib/backend'
import { deviceId } from '@/lib/notify'
import { type PushFacts, type PushState, keyBytes, pushStateOf } from '@/lib/pushState'
import type { Subscription } from '@/types'
import { report } from '@/lib/report'

const sameKey = (a: ArrayBuffer | null, b: Uint8Array) =>
  !!a && new Uint8Array(a).length === b.length && new Uint8Array(a).every((x, i) => x === b[i])

const ios = () =>
  /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1)
const standalone = () =>
  (navigator as Navigator & { standalone?: boolean }).standalone === true ||
  matchMedia('(display-mode: standalone)').matches
const capable = () =>
  window.isSecureContext && 'serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window

async function registration() {
  return (await navigator.serviceWorker.getRegistration('/')) ?? null
}

/** `subscription.toJSON()` as the host takes it, or null for one without its keys. */
function plain(sub: PushSubscription): Subscription | null {
  const j = sub.toJSON()
  return j.endpoint && j.keys?.p256dh && j.keys.auth
    ? { endpoint: j.endpoint, keys: { p256dh: j.keys.p256dh, auth: j.keys.auth } }
    : null
}

/** This page's Web Push: its state, how many devices the host sends to, and what turns it on and off. */
export function usePush() {
  const state = ref<PushState>('unsupported')
  const devices = ref(0)
  const busy = ref(false)
  /** What went wrong the last time (the host's words, or the browser's). */
  /** What went wrong, as the backend said it (shown with `host()`). */
  const error = ref<unknown>('')
  /** A test message was just sent. */
  const tested = ref(false)
  const mine = deviceId()

  async function refresh() {
    try {
      const there = await api.pushStatus(mine)
      devices.value = there.devices
      let here = false
      if (capable()) here = !!(await (await registration())?.pushManager.getSubscription())
      state.value = pushStateOf({
        capable: readOnly() && capable(),
        ios: ios(),
        standalone: standalone(),
        permission: 'Notification' in window ? Notification.permission : 'default',
        here,
        there: there.subscribed,
      })
    } catch (e) {
      // Asked again when the page opens again.
      report('push.status')(e)
    }
  }

  /** Run `job` as one thing at a time, keeping what went wrong to show. */
  async function run(job: () => Promise<void>) {
    if (busy.value) return
    busy.value = true
    error.value = ''
    try {
      await job()
    } catch (e) {
      error.value = e
    } finally {
      busy.value = false
      await refresh()
    }
  }

  /** Ask for the permission (this must come from a tap), subscribe, and tell the host. */
  const enable = () =>
    run(async () => {
      if ((await Notification.requestPermission()) !== 'granted') return
      const key = keyBytes(await api.pushKey())
      const reg = await navigator.serviceWorker.register('/sw.js', { scope: '/' })
      await navigator.serviceWorker.ready
      let sub = await reg.pushManager.getSubscription()
      // One made against another key (the host's was made again) is of no use.
      if (sub && !sameKey(sub.options.applicationServerKey, key)) {
        await sub.unsubscribe()
        sub = null
      }
      sub ??= await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key })
      const p = plain(sub)
      if (!p) throw new Error('subscription has no keys')
      await api.pushSubscribe(mine, p)
    })

  const disable = () =>
    run(async () => {
      await api.pushUnsubscribe(mine)
      await (await (await registration())?.pushManager.getSubscription())?.unsubscribe()
    })

  const test = () =>
    run(async () => {
      await api.pushTest(mine)
      tested.value = true
      setTimeout(() => (tested.value = false), 3000)
    })

  return { state, devices, busy, error, tested, refresh, enable, disable, test }
}

/** The browser may have made a new subscription since (they are renewed): the host is told again when this page opens. */
export async function resyncPush() {
  if (!readOnly() || !capable() || Notification.permission !== 'granted') return
  try {
    const sub = await (await registration())?.pushManager.getSubscription()
    const p = sub && plain(sub)
    if (p) await api.pushSubscribe(deviceId(), p)
  } catch (e) {
    // Tried again the next time the page opens.
    report('push.resubscribe')(e)
  }
}
