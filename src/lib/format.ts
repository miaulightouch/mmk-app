import { ref } from 'vue'
import type { Prefs } from '@/types'
import { t } from '@/lib/i18n'

const nf = new Intl.NumberFormat('en-US')

export type Units = Prefs['units']
/** Large-number suffixes: 萬 / 億, or K / M / B. Set by the preferences store (stores/prefs.ts), which
 * keeps and shares it with the other display preferences; read here so formatting stays a plain function. */
export const units = ref<Units>('cjk')

export const fmt = (n: number) => nf.format(Math.round(n))

/** n / unit, with fewer decimals as it grows. */
const scaled = (n: number, unit: number, suffix: string) => {
  const x = n / unit
  return x.toFixed(x >= 100 ? 0 : x >= 10 ? 1 : 2) + suffix
}

/** Suffixes of 10^4 and 10^8: 萬／億 (万／億 in Japanese). */
const wan = () => t('common.unitWan')
const yi = () => t('common.unitYi')

export function compact(n: number) {
  if (units.value === 'en') {
    if (n >= 1e9) return scaled(n, 1e9, 'B')
    if (n >= 1e6) return scaled(n, 1e6, 'M')
    if (n >= 1e4) return scaled(n, 1e3, 'K')
    return fmt(n)
  }
  if (n >= 1e8) return (n / 1e8).toFixed(n >= 1e10 ? 0 : 2) + yi()
  if (n >= 1e4) return (n / 1e4).toFixed(n >= 1e6 ? 0 : 1) + wan()
  return fmt(n)
}

/** Up to seven characters: full digits below a million, then a suffix with decimals. */
export function rate(n: number) {
  if (units.value === 'en') {
    if (n >= 1e9) return scaled(n, 1e9, 'B')
    if (n >= 1e6) return scaled(n, 1e6, 'M')
    return fmt(n)
  }
  if (n >= 1e8) return (n / 1e8).toFixed(n >= 1e10 ? 0 : 2) + yi()
  if (n >= 1e6) return (n / 1e4).toFixed(n >= 1e7 ? 0 : 1) + wan()
  return fmt(n)
}
export function dur(s: number) {
  s = Math.max(0, Math.round(s))
  const m = Math.floor(s / 60)
  return `${m}:${String(s % 60).padStart(2, '0')}`
}

export const pct = (x: number) => (x * 100).toFixed(1) + '%'

/**
 * How many are in a ranking: `shown` rows, of the `listed` the view sent, of `total` on our side. When the view
 * left some out (only the top ones are sent) and the rows are all of those sent, both counts are told.
 */
export function rankCount(shown: number, listed: number, total: number): string {
  if (!shown) return ''
  return total > listed && shown === listed
    ? t('common.topListed', { total, listed })
    : t('common.playersN', { n: shown })
}

/** Date and 24-hour time, e.g. 2026/12/04 21:57. */
export const when = (unix: number) => {
  const d = new Date(unix * 1000)
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}/${p(d.getMonth() + 1)}/${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`
}
