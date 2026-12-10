// Updates of the app itself (src-tauri/src/update.rs): the app looks for them at start and every few hours
// and keeps what it found; the window reads that (a window made again from the tray does not look again).
// Installed from the settings.
import { defineStore } from 'pinia'
import { ref } from 'vue'
import { api, listen } from '@/lib/backend'
import { asMsg } from '@/lib/i18n'
import type { BuildInfo, Msg, UpdaterState } from '@/types'
import { report } from '@/lib/report'

export const useUpdateStore = defineStore('update', () => {
  /** What the host runs. */
  const build = ref<BuildInfo | null>(null)
  /** A newer version on offer. */
  const latest = ref<string | null>(null)
  const checked = ref(false)
  const checking = ref(false)
  const installing = ref(false)
  /** Installed, but it could not be started: MMK has to be opened again by hand. */
  const reopen = ref(false)
  /** Share downloaded while installing, 0–1; null while the size is unknown. */
  const progress = ref<number | null>(null)
  const error = ref<Msg | ''>('')

  function apply(s: UpdaterState) {
    latest.value = s.latest
    checked.value = s.checked
    checking.value = s.checking
    if (!installing.value) error.value = s.error ?? ''
  }

  /** What the app found so far, and what it finds later. */
  async function follow() {
    await listen<UpdaterState>('update-state', apply)
    apply(await api.updateState())
  }

  async function loadBuild() {
    if (!build.value) build.value = (await api.buildInfo().catch(report('buildInfo'))) ?? null
  }

  /** Look again now. */
  async function check() {
    if (checking.value) return
    checking.value = true
    error.value = ''
    try {
      apply(await api.checkUpdate())
    } catch (e) {
      error.value = asMsg(e)
      checking.value = false
    }
  }

  /** Download the new version and restart into it; on success the app exits. */
  async function install() {
    if (installing.value || reopen.value) return
    installing.value = true
    progress.value = null
    error.value = ''
    const stop = await listen<[number, number]>('update-progress', ([got, total]) => (progress.value = total ? got / total : null))
    try {
      if (!(await api.installUpdate())) {
        reopen.value = true
        installing.value = false
      }
    } catch (e) {
      error.value = asMsg(e)
      installing.value = false
    } finally {
      stop()
    }
  }

  return { build, latest, checked, checking, installing, reopen, progress, error, follow, loadBuild, check, install }
})
