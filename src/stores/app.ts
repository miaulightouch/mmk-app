// Engine status and settings.
import { defineStore } from 'pinia'
import { ref, shallowRef, watch } from 'vue'
import { api, readOnly } from '@/lib/backend'
import { setLangPref } from '@/lib/i18n'
import type { Config, Status } from '@/types'

/** The engine's status; only its state until the app first sends one, or when the app cannot be reached. */
export type ShownStatus = Partial<Status> & Pick<Status, 'state'>

export const useAppStore = defineStore('app', () => {
  const status = shallowRef<ShownStatus>({ state: 'idle' })
  const config = ref<Config | null>(null)
  /** A viewer opened with the admin key: it may change the host's settings (the app's own window always may). */
  const admin = ref(false)

  // The app's window speaks the language set in its config (a viewer keeps its own: its settings page).
  watch(config, (c) => c && !readOnly() && setLangPref(c.language))

  async function saveConfig(next: Config) {
    const prev = config.value
    const live = status.value.state === 'live'
    const keys = ['device', 'deviceManual', 'port', 'saveCaptures', 'captureLimitBy', 'captureDays', 'captureCount', 'captureDir'] as const
    const restart = live && keys.some((k) => next[k] !== prev?.[k])
    await api.setConfig(next)
    config.value = next
    if (restart || !live) await api.startLive().catch(() => {})
  }

  return { status, config, admin, saveConfig }
})
