import type { SourceSummary } from '../combat/client'
import type { Locale } from '../combat/i18n'

export type Snapshot = {
  locale: Locale
  notice: boolean
  workSeconds?: number | null
  workNotice?: boolean
  damage: Pick<SourceSummary, 'target' | 'version' | 'completeness'> & {
    protocolVersionState: 'unknown' | 'verified' | 'compatible' | 'protocolDisabled'
    count: number
    duration: string | null
    total: string
    estimated: boolean
    rows: { instanceId: string, damage: string | null }[]
  } | null
}
