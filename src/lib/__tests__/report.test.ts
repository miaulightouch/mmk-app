import { afterEach, expect, test, vi } from 'vitest'
import { askStanding, dismissProblems, problemGone, problems, report, showProblem, type Told } from '../report'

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

test('a failure the backend tells is kept for the status bar, once while it lasts', () => {
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  report('save', { show: true })(new Error('disk full'))
  for (let i = 0; i < 5; i++)
    showProblem({ where: 'err.progress.unreadable', message: { key: 'err.progress.unreadable', params: {} } })
  expect(problems.value.map((p) => p.where)).toEqual(['save', 'err.progress.unreadable'])
  // Shown in the page's language.
  expect(problems.value[1]!.message).toMatch(/進度檔/)
})

test('a failure the backend says is over leaves the list, the others stay', () => {
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  report('save', { show: true })(new Error('disk full'))
  showProblem({ where: 'err.progress.unreadable', message: 'progress.json' })
  problemGone('err.progress.unreadable')
  expect(problems.value.map((p) => p.where)).toEqual(['save'])
})

/** An answer to the `problems` command that comes when `answer` is called. */
function later() {
  let answer!: (t: Told[]) => void
  const asked = new Promise<Told[]>((r) => (answer = r))
  return { ask: () => asked, answer }
}

test('a problem over while the ones standing are asked for is not shown again by the answer', async () => {
  showProblem({ where: 'startLive', message: 'no capture driver' })
  const { ask, answer } = later()
  const done = askStanding(ask)
  // Over after the backend answered, before the answer is here.
  problemGone('startLive')
  answer([{ where: 'startLive', message: 'no capture driver' }])
  await done
  expect(problems.value).toEqual([])
})

test('a problem told while the ones standing are asked for stays, though the answer was made before it', async () => {
  const { ask, answer } = later()
  const done = askStanding(ask)
  showProblem({ where: 'err.progress.unwritable', message: 'not written' })
  answer([])
  await done
  expect(problems.value.map((p) => p.where)).toEqual(['err.progress.unwritable'])
  // Heard while that ask was under way only: a later answer without it drops it.
  await askStanding(async () => [])
  expect(problems.value).toEqual([])
})

test('a failed ask leaves the problems shown and is logged', async () => {
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
  showProblem({ where: 'startLive', message: 'no capture driver' })
  await askStanding(async () => {
    throw new Error('lost')
  })
  expect(problems.value.map((p) => p.where)).toEqual(['startLive'])
  expect(warn).toHaveBeenCalledOnce()
})
