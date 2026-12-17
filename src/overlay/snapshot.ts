import type { SourceSummary } from '../combat/client'
import type { Locale } from '../combat/i18n'

export type Point = [number, number]
export type MiniMap = { here: Point, party: Point[], gates: Point[] }

export type Snapshot = {
  minimap?: MiniMap | null
  locale: Locale
  notice: boolean
  workSeconds?: number | null
  reminders?: readonly import('../settings/desktop').Reminder[]
  damage: Pick<SourceSummary, 'target' | 'version' | 'completeness'> & {
    protocolVersionState: 'unknown' | 'verified' | 'compatible' | 'protocolDisabled'
    count: number
    duration: string | null
    total: string
    estimated: boolean
    rows: { instanceId: string, damage: string | null }[]
  } | null
}
