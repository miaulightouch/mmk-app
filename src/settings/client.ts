import { invoke } from '@tauri-apps/api/core'
import type { Locale } from '../combat/i18n'

export type Desktop = {
  tray: boolean, overlay: boolean, corner: 'topLeft' | 'topRight' | 'bottomLeft' | 'bottomRight'
  inApp: boolean, windows: boolean, onOverlay: boolean
  quiet: boolean, start: number, end: number
}
export const defaults: Desktop = { tray: false, overlay: false, corner: 'topRight', inApp: false, windows: false, onOverlay: false, quiet: false, start: 1320, end: 420 }
export type DesktopStatus = {
  tray: 'off' | 'ready' | 'failed'
  overlay: 'off' | 'ready' | 'waiting' | 'paused' | 'failed'
}
export type Delivery = Record<'inApp' | 'windows' | 'onOverlay', 'off' | 'suppressed' | 'unavailable' | 'failed' | 'submitted'>
export type SettingsValues = { desktop: Desktop, locale: Locale | null, automatic: boolean, field: boolean }
export type SettingsRead = {
  values: SettingsValues
  invalid: (keyof SettingsValues)[]
  blocked: 'readFailed' | 'unavailable' | 'unsupportedVersion' | null
}

export const settingsClient = {
  status: () => invoke<DesktopStatus>('desktop_status'),
  test: () => invoke<Delivery>('desktop_test'),
  read: () => invoke<SettingsRead>('settings_read'),
  apply: (values: SettingsValues, baseline: SettingsRead) =>
    invoke<SettingsRead>('settings_apply', { values, baseline }),
}
