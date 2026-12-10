import { afterEach, expect, test, vi } from 'vitest'
import { dismissProblems, problems, report } from '../report'

afterEach(() => {
  dismissProblems()
  vi.restoreAllMocks()
})

test('a failure is logged, and kept for the status bar only when asked for', () => {
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
  report('background')(new Error('nope'))
  expect(warn).toHaveBeenCalledOnce()
  expect(problems.value).toEqual([])
  report('save', { show: true })(new Error('disk full'))
  expect(warn).toHaveBeenCalledTimes(2)
  expect(problems.value.map((p) => [p.where, p.message])).toEqual([['save', 'disk full']])
})

test('only the last few are kept, and a non-Error is shown as text', () => {
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  for (const n of [1, 2, 3, 4]) report(`w${n}`, { show: true })(`e${n}`)
  expect(problems.value.map((p) => p.message)).toEqual(['e2', 'e3', 'e4'])
})
