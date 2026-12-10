// The notices: those sent and those to come (in this device's language, as the host puts them), the ones popped up
// now, and what this device does with them (its own: lib/notify.ts).
import { defineStore } from 'pinia'
import { computed, ref, watch } from 'vue'
import { api, readOnly } from '@/lib/backend'
import { lang, langPref } from '@/lib/i18n'
import { browserTag, DEFAULT_PREFS, deviceId, popsUp, unreadCount, withNotice } from '@/lib/notify'
import { usePersisted } from '@/lib/persisted'
import { resyncPush } from '@/lib/push'
import type { DevicePrefs, Notification } from '@/types'
import { report } from '@/lib/report'

/** How long a pop-up stays (ms), and how many show at once. */
const TOAST_MS = 8000
const TOASTS_MAX = 3

export const useNotifyStore = defineStore('notify', () => {
  const items = ref<Notification[]>([])
  const upcoming = ref<Notification[]>([])
  const toasts = ref<Notification[]>([])
  /** The id of the newest notice looked at. */
  const seen = usePersisted<number>('mmk.notify.seen', 0)
  const prefs = usePersisted<DevicePrefs>('mmk.notify.prefs', DEFAULT_PREFS)
  const unread = computed(() => unreadCount(items.value, seen.value))

  async function load() {
    try {
      const l = await api.notifications(deviceId())
      items.value = l.items
      upcoming.value = l.upcoming
      // The host's list started over (another game service, or its file was removed): what was seen is of the old one.
      const top = l.items[0]?.id ?? 0
      if (top < seen.value) seen.value = top
    } catch (e) {
      // Asked again on the next reconnect.
      report('notifications')(e)
    }
  }

  /** Tell the host this device's language and choices (it never changes them). */
  const register = () =>
    api
      .notifyDevice(deviceId(), langPref.value, browserTag(), {
        toasts: prefs.value.toasts,
        muted: [...prefs.value.muted],
      })
      .catch(report('notify.register'))

  /** A notice just sent. */
  function hear(n: Notification | null) {
    if (!n) return
    // A try (the settings' 試發): popped up only, not in the list.
    if (n.id === 0) {
      if (popsUp(n, prefs.value, readOnly())) pop(n)
      return
    }
    const had = items.value.some((x) => x.id === n.id)
    items.value = withNotice(items.value, n)
    if (!had && popsUp(n, prefs.value, readOnly())) pop(n)
    // What is to come changed with it.
    void load()
  }

  function pop(n: Notification) {
    toasts.value = [...toasts.value, n].slice(-TOASTS_MAX)
    setTimeout(() => dismiss(n.id), TOAST_MS)
  }
  function dismiss(id: number) {
    toasts.value = toasts.value.filter((x) => x.id !== id)
  }
  /** Every notice listed is seen now. */
  function markRead() {
    seen.value = Math.max(seen.value, items.value[0]?.id ?? 0)
  }

  let started = false
  /** Say what this device is, and fetch the list; again whenever its language or choices change. */
  async function start() {
    if (started) return
    started = true
    await register()
    await load()
    void resyncPush()
    watch([lang, langPref, () => JSON.stringify(prefs.value)], async () => {
      await register()
      await load()
    })
  }

  return { items, upcoming, toasts, seen, prefs, unread, load, hear, dismiss, markRead, start }
})
