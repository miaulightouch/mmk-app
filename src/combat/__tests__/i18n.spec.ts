import { expect, it } from 'vitest'
import { formatMemory, formatSummary, recordingNotice, strings } from '../i18n'
import { sample } from './fixture'
import type { EncounterSummary } from '../client'

it('labels only the selected full encounter that ended at recording EOF', () => {
  const span: EncounterSummary = {
    firstTsNs: '0', firstIngestOrder: '42', lastTsNs: '12', lastIngestOrder: '84',
    idleEndNs: null, hits: 2, end: { reason: 'recordingEof', tsNs: '18' },
  }
  const page = sample({ ended: true, encounters: [span] })
  expect(recordingNotice(page, 'zh-TW')).toBeNull()
  page.encounter = {
    target: page.target, version: page.version, firstTsNs: '0', firstIngestOrder: '42',
  }
  expect(recordingNotice(page, 'zh-TW')).toBe('只統計到錄檔結尾')
  expect(recordingNotice(page, 'ja')).toBe('記録の末尾までの集計です')
  expect(recordingNotice(page, 'en')).toBe('Stats stop at the end of the recording')
  expect(recordingNotice({ ...page, version: '2' }, 'en')).toBeNull()
  expect(recordingNotice({ ...page, range: { startNs: '0', endNs: '10' } }, 'en')).toBeNull()
  expect(recordingNotice({ ...page, target: { session: { process: '1', source: '2' } } }, 'en')).toBeNull()
  expect(recordingNotice({ ...page, encounters: [{ ...span, firstIngestOrder: '41' }] }, 'en')).toBeNull()
  for (const end of [null, { reason: 'idle', tsNs: '27' }, { reason: 'zone', tsNs: '17', ingestOrder: '99' }] as const) {
    expect(recordingNotice({ ...page, encounters: [{ ...span, end }] }, 'en')).toBeNull()
  }
})

it('supports every message in all three locales', () => {
  for (const locale of ['en', 'ja'] as const) {
    expect(Object.keys(strings[locale]).sort()).toEqual(Object.keys(strings['zh-TW']).sort())
  }
})

it.each([
  [null, '—'], [0, '0 MB'], [999000000, '999 MB'], [1000000000, '1 GB'], [1250000000, '1.25 GB'],
] as const)('formats decimal memory in bytes (%s)', (bytes, text) => {
  expect(formatMemory(bytes)).toBe(text)
})

it.each([
  [null, '—'], [0, '0'], [9999, '9,999'], [10000, '1萬'], [14000000, '1,400萬'],
  [14006300, '1,400.63萬'], [99999999, '10,000萬'], [100000000, '1億'], [140000000, '1.4億'],
] as const)('formats a summary value without premature unit changes (%s)', (value, expected) => {
  expect(formatSummary(value)).toBe(expected)
})

it('reduces precision in narrow cards without changing the source value', () => {
  expect(formatSummary(14006300, true)).toBe('1,401萬')
  expect(formatSummary(1234567, true)).toBe('123.5萬')
  expect(formatSummary(123456, true)).toBe('12.35萬')
})

it('uses local summary units', () => {
  expect(formatSummary(14000000, true, 'ja')).toBe('1,400万')
  expect(formatSummary(14000000, true, 'en')).toBe('14M')
})
