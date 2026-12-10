// Engine status and settings.
import { defineStore } from 'pinia'
import { ref, shallowRef, watch } from 'vue'
import { api, listen, readOnly } from '@/lib/backend'
import { setGameRegion, setLangPref } from '@/lib/i18n'
import type { Config, Status } from '@/types'
import { report } from '@/lib/report'
import { changed } from '@/lib/changed'

/** The engine's status; only its state until the app first sends one, or when the app cannot be reached. */
export type ShownStatus = Partial<Status> & Pick<Status, 'state'>

export const useAppStore = defineStore('app', () => {
  const status = shallowRef<ShownStatus>({ state: 'idle' })
  const config = ref<Config | null>(null)
  /** A viewer opened with the admin key: it may change the host's settings (the app's own window always may). */
  const admin = ref(false)

  // The app's window speaks the language set in its config (a viewer keeps its own: its settings page).
  watch(config, (c) => c && !readOnly() && setLangPref(c.language))

  // The service MMK follows decides the language when that is chosen. It changes only as MMK starts again, so a
  // viewer asks again whenever it reconnects (lib/web.ts sends `region` then).
  const loadRegion = () =>
    api
      .regionInfo()
      .then((r) => setGameRegion(r.active))
      .catch(report('region'))
  void loadRegion()
  void listen<{ active: string }>('region', (r) => setGameRegion(r.active))

  /** Save the settings of `next` that differ from `base`, the settings the form was filled from: only those are sent,
   * so what another page changed meanwhile stays. The app starts capture again when it has to. */
  async function saveConfig(next: Config, base: Config | null) {
    config.value = await api.setConfig(changed(base, next))
  }

  /** The app's language, kept at once (the settings page's form holds the rest until saved). */
  async function setLanguage(language: Config['language']) {
    if (!config.value || config.value.language === language) return
    config.value = await api.setConfig({ language })
  }

  return { status, config, admin, saveConfig, setLanguage }
})
