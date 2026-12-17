import { ref } from 'vue'

export function createWakeControl() {
  const enabled = ref(false)
  const active = ref(false)
  const failed = ref(false)
  let lock: WakeLockSentinel | undefined
  let generation = 0

  function release() {
    generation++
    const old = lock
    lock = undefined
    active.value = false
    if (old) void old.release().catch(() => {})
  }

  function fail() {
    stop()
    failed.value = true
  }

  async function refresh() {
    release()
    if (!enabled.value || document.hidden) return
    const attempt = generation
    try {
      const next = await navigator.wakeLock.request('screen')
      if (attempt !== generation) {
        await next.release()
        return
      }
      if (next.released) return fail()
      lock = next
      active.value = true
      next.addEventListener('release', () => {
        if (lock !== next) return
        lock = undefined
        active.value = false
        if (!document.hidden) fail()
      }, { once: true })
    } catch {
      if (attempt === generation) fail()
    }
  }

  function stop() {
    document.removeEventListener('visibilitychange', refresh)
    enabled.value = failed.value = false
    release()
  }

  function toggle() {
    if (enabled.value) return stop()
    failed.value = false
    enabled.value = true
    document.addEventListener('visibilitychange', refresh)
    void refresh()
  }

  return { enabled, active, failed, toggle, stop }
}

export const screenWake = createWakeControl()
