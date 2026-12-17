import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import type { SettingsRead, SettingsValues } from '../../settings/client'
import { useSettingsStore } from '../settings'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn<typeof invoke>() }))
const rpc = vi.mocked(invoke)
const desktop = { tray: false, overlay: false, minimap: false, corner: 'topRight', inApp: false, windows: false, onOverlay: false, mobile: false, quiet: false, start: 1320, end: 420 } as const
const initial: SettingsRead = {
  values: { desktop, locale: null, automatic: true, field: false }, invalid: [], blocked: null,
}
const values: SettingsValues = { desktop, locale: 'ja', automatic: false, field: true }
const saved = { ...initial, values }

beforeEach(() => {
  setActivePinia(createPinia())
  rpc.mockReset().mockResolvedValue(initial)
})
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

it('allows a fresh read after startup stalls and isolates the abandoned response', async () => {
  vi.useFakeTimers()
  const read = Promise.withResolvers<SettingsRead>()
  rpc.mockReturnValueOnce(read.promise)
  const store = useSettingsStore()
  const init = store.init()
  await vi.advanceTimersByTimeAsync(10_000)
  expect(store.reading).toBe(false)
  await init
  expect(store.error).toBe('readFailed')
  rpc.mockResolvedValueOnce(saved)
  await store.reload()
  read.resolve(initial)
  await vi.advanceTimersByTimeAsync(0)
  expect(store.committed).toEqual(saved)
})

it('keeps an unanswered write pending across mismatches, then ignores a late reply', async () => {
  vi.useFakeTimers()
  const write = Promise.withResolvers<SettingsRead>()
  const store = useSettingsStore()
  await store.init()
  rpc.mockReturnValueOnce(write.promise)
  const saving = store.apply(values)
  await vi.advanceTimersByTimeAsync(15_000)
  expect(store.writing).toBe(false)
  await saving
  expect(store.pending).toEqual(values)
  expect(invoke).toHaveBeenLastCalledWith('settings_read')
  await store.reload()
  await store.apply(values)
  expect(store.pending).toEqual(values)
  expect(invoke).toHaveBeenCalledTimes(4)
  rpc.mockResolvedValueOnce(saved)
  await store.reload()
  expect(store.pending).toBeNull()
  expect(store.committed).toEqual(saved)
  await store.apply(initial.values)
  write.resolve(saved)
  await vi.advanceTimersByTimeAsync(0)
  expect(store.committed).toEqual(initial)
})

it('requires a read begun after a timed-out write settles to release a mismatch', async () => {
  vi.useFakeTimers()
  const write = Promise.withResolvers<SettingsRead>()
  const check = Promise.withResolvers<SettingsRead>()
  const store = useSettingsStore()
  await store.init()
  rpc.mockReturnValueOnce(write.promise).mockReturnValueOnce(check.promise)
  const saving = store.apply(values)
  await vi.advanceTimersByTimeAsync(5_000)
  expect(invoke).toHaveBeenLastCalledWith('settings_read')
  write.reject('writeFailed')
  check.resolve(initial)
  await saving
  expect(store.pending).toEqual(values)
  await store.reload()
  expect(store.pending).toBeNull()
  expect(store.error).toBe('writeFailed')
})

it('abandons a stalled verification without letting it overwrite a later read', async () => {
  vi.useFakeTimers()
  const check = Promise.withResolvers<SettingsRead>()
  const store = useSettingsStore()
  await store.init()
  rpc.mockRejectedValueOnce(new Error()).mockReturnValueOnce(check.promise)
  const saving = store.apply(values)
  await vi.advanceTimersByTimeAsync(10_000)
  expect(store.writing || store.reading).toBe(false)
  await saving
  expect(store.pending).toEqual(values)
  rpc.mockResolvedValueOnce(saved)
  await store.reload()
  check.resolve(initial)
  await vi.advanceTimersByTimeAsync(0)
  expect(store.pending).toBeNull()
  expect(store.committed).toEqual(saved)
})

it.each([['ja-JP', 'ja'], ['en-US', 'en'], ['fr', 'zh-TW']])('uses %s until explicitly set', async (language, expected) => {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue(language)
  const store = useSettingsStore()
  await store.init()
  expect(store.locale).toBe(expected)
  rpc.mockResolvedValue({ ...initial, values: { ...values, locale: 'en' } })
  await store.reload()
  expect(store.locale).toBe('en')
})

it('shares initialization and ignores late replies after reload', async () => {
  let finish!: (read: SettingsRead) => void
  rpc.mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
  const store = useSettingsStore()
  const started = Promise.all([store.init(), store.init()])
  expect(invoke).toHaveBeenCalledTimes(1)
  expect(invoke).toHaveBeenCalledWith('settings_read')
  rpc.mockResolvedValueOnce(saved)
  await store.reload()
  finish(initial)
  await started
  await store.init()
  expect(store.committed).toEqual(saved)
  expect(invoke).toHaveBeenCalledTimes(2)
})

it('sends one complete snapshot including an unspecified locale', async () => {
  const store = useSettingsStore()
  await store.init()
  const values = { desktop, locale: null, automatic: false, field: false }
  rpc.mockResolvedValueOnce({ ...initial, values })
  await Promise.all([store.apply(values), store.apply(values)])
  expect(invoke).toHaveBeenLastCalledWith('settings_apply', { values, baseline: initial })
  expect(invoke).toHaveBeenCalledTimes(2)
  expect(store.committed?.values).toEqual(values)
})

it('does not report success on a conflict even if the new snapshot matches the draft', async () => {
  const store = useSettingsStore()
  await store.init()
  rpc.mockRejectedValueOnce('conflict').mockResolvedValueOnce(saved)
  await store.apply(values)
  expect(invoke).toHaveBeenLastCalledWith('settings_read')
  expect(store.committed).toEqual(saved)
  expect(store.pending).toBeNull()
  expect(store.error).toBe('conflict')
})

it('blocks retries when the refresh after a conflict fails', async () => {
  const store = useSettingsStore()
  await store.init()
  rpc.mockRejectedValueOnce('conflict').mockRejectedValueOnce(new Error())
  await store.apply(values)
  await store.apply(values)
  expect(invoke).toHaveBeenCalledTimes(3)
  expect(store.pending).toBeNull()
  expect(store.blocked).toBe(true)
  rpc.mockResolvedValueOnce(saved)
  await store.reload()
  expect(store.error).toBeNull()
  await store.apply(initial.values)
  expect(invoke).toHaveBeenLastCalledWith('settings_apply', { values: initial.values, baseline: saved })
})

it('retains committed values after an explicit failure', async () => {
  const store = useSettingsStore()
  await store.init()
  rpc.mockRejectedValueOnce('writeFailed')
  await store.apply(values)
  expect(invoke).toHaveBeenCalledTimes(2)
  expect(store.error).toBe('writeFailed')
  expect(store.committed).toEqual(initial)
})

it.each([
  [saved, null],
  [initial, 'writeFailed'],
  [{ ...saved, values: { ...values, field: false } }, 'writeFailed'],
  [{ ...saved, invalid: ['field'] }, 'invalid'],
])('checks all fields after losing a reply (%j)', async (actual, error) => {
  const store = useSettingsStore()
  await store.init()
  rpc.mockRejectedValueOnce(new Error()).mockResolvedValueOnce(actual)
  await store.apply(values)
  expect(invoke).toHaveBeenLastCalledWith('settings_read')
  expect(store.error).toBe(error)
  expect(store.committed).toEqual(actual)
})

it('blocks resubmission until a failed verification can be retried', async () => {
  const store = useSettingsStore()
  await store.init()
  rpc.mockRejectedValueOnce(new Error()).mockRejectedValueOnce(new Error())
  await store.apply(values)
  await store.apply(values)
  expect(invoke).toHaveBeenCalledTimes(3)
  expect(store.pending).toEqual(values)
  expect(store.committed).toEqual(initial)
  rpc.mockResolvedValueOnce({ ...initial, blocked: 'unavailable' })
  await store.reload()
  expect(store.pending).toEqual(values)
  rpc.mockResolvedValueOnce(saved)
  await store.reload()
  expect(store.pending).toBeNull()
  expect(store.error).toBeNull()
  expect(store.committed).toEqual(saved)
})
