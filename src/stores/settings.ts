import { defineStore } from 'pinia'
import { computed, ref, shallowRef } from 'vue'
import { settingsClient, type SettingsRead, type SettingsValues } from '../settings/client'
import { useCoreStore } from './core'
import type { Locale } from '../combat/i18n'

type SettingsError = SettingsRead['blocked'] | 'writeFailed' | 'invalid' | 'conflict'

const timedOut = Symbol('settings timeout')

async function withDeadline(request: Promise<SettingsRead>) {
  let timer: ReturnType<typeof setTimeout> | undefined
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(timedOut), 5_000)
  })
  try {
    return await Promise.race([request, timeout])
  } finally {
    clearTimeout(timer)
  }
}

export function sameValues(a: SettingsValues, b: SettingsValues) {
  return (Object.keys(a.desktop) as (keyof typeof a.desktop)[]).every(key => a.desktop[key] === b.desktop[key]) &&
    a.locale === b.locale && a.automatic === b.automatic && a.field === b.field
}

export const useSettingsStore = defineStore('settings', () => {
  const language = navigator.language.split('-')[0]?.toLowerCase()
  const fallback: Locale = language === 'ja' || language === 'en' ? language : 'zh-TW'
  const committed = shallowRef<SettingsRead | null>(null)
  const core = useCoreStore()
  const recordingLocale = ref<Locale | null>(null)
  const locale = computed(() => core.mode === 'recording'
    ? recordingLocale.value ?? fallback
    : committed.value?.values.locale ?? fallback)
  const reading = ref(false)
  const writing = ref(false)
  const error = ref<SettingsError>(null)
  const pending = shallowRef<SettingsValues | null>(null)
  const blocked = computed(() => {
    const reason = error.value
    return !committed.value || !!committed.value.blocked ||
      reason === 'readFailed' || reason === 'unavailable' || reason === 'unsupportedVersion'
  })

  let initial: Promise<void> | undefined
  let generation = 0
  let outstanding: Promise<SettingsRead> | undefined

  async function read() {
    const id = ++generation
    // A timeout cannot cancel a native write. A mismatch is conclusive only
    // if the write had already settled when this read began.
    const mayStillWrite = !!outstanding
    reading.value = true
    try {
      const result = await withDeadline(settingsClient.read())
      if (id !== generation) return
      error.value = result.blocked
      if (result.blocked && committed.value) return
      // Every new read invalidates previous repair confirmations.
      committed.value = { ...result }
      if (pending.value) {
        const matches = !result.invalid.length && sameValues(result.values, pending.value)
        if (!matches && mayStillWrite) return
        error.value = matches ? null : result.invalid.length ? 'invalid' : 'writeFailed'
        pending.value = null
        outstanding = undefined
      }
    } catch {
      if (id === generation) error.value = 'readFailed'
    } finally {
      if (id === generation) reading.value = false
    }
  }

  function init() {
    return initial ??= read()
  }

  async function reload() {
    if (!writing.value) await read()
  }

  async function apply(values: SettingsValues) {
    const baseline = committed.value
    if (!baseline || reading.value || writing.value || blocked.value || pending.value) return
    const candidate = { ...values, desktop: { ...values.desktop } }
    writing.value = true
    error.value = null
    let request: Promise<SettingsRead> | undefined
    try {
      request = settingsClient.apply(candidate, baseline)
      committed.value = await withDeadline(request)
    } catch (reason) {
      if (reason === 'conflict') {
        // The writer rejected this draft. Refresh for review without
        // claiming success or retrying, even if the new values match.
        await read()
        if (!error.value) error.value = committed.value?.invalid.length ? 'invalid' : 'conflict'
      } else if (reason === 'writeFailed' || reason === 'invalid' || reason === 'readFailed' ||
          reason === 'unavailable' || reason === 'unsupportedVersion') {
        error.value = reason
      } else {
        // Transport failure can arrive after the file was replaced. Keep the
        // candidate until a successful read resolves the outcome, across routes.
        if (reason === timedOut && request) {
          outstanding = request
          // Late replies may only release their own fence. Never publish
          // their payload over a newer read or a subsequent write.
          const settled = () => {
            if (outstanding === request) outstanding = undefined
          }
          void request.then(settled, settled)
        }
        pending.value = candidate
        await read()
      }
    } finally {
      writing.value = false
    }
  }

  return { committed, locale, recordingLocale, reading, writing, error, blocked, pending, init, reload, apply }
})
