import { describe, expect, it, vi } from 'vitest'

const client = vi.hoisted(() => ({
  stressConfig: vi.fn<() => Promise<unknown>>(),
  stressFinish: vi.fn<(result: string) => Promise<void>>(),
}))
vi.mock('../client', () => client)

import { levelsError } from '../levels'
import { realDeps, runAuto, stressMode, type LevelResult } from '../stress'

type Store = Parameters<typeof runAuto>[0]

/** Stands in for the router call that opens the page with the fact list. */
const showPanel = vi.fn<() => Promise<void>>(async () => {})

function result(over: Partial<LevelResult> = {}): LevelResult {
  const p = { n: 0, p50: 0, p99: 0, max: 0 }
  return {
    level: { factsPerSec: 100, factBytes: 8, seconds: 1 },
    ended: true,
    interrupted: false,
    factsReceived: 100,
    factsExpected: 100,
    paintMs: p,
    fps: 60,
    frameMsP99: 16,
    factsPerSec: p,
    bytesPerSec: p,
    missing: 0,
    outOfOrder: 0,
    appDropped: 0,
    coreFactsDropped: 0,
    pongRttMs: p,
    ...over,
  }
}

describe('levelsError', () => {
  it('accepts clean levels, and drops that were counted', () => {
    expect(levelsError([result(), result({ factsReceived: 90, appDropped: 4, coreFactsDropped: 6 })])).toBe('')
  })

  it('rejects a level that did not end or was interrupted', () => {
    expect(levelsError([result({ ended: false })])).toContain('level 0')
    expect(levelsError([result(), result({ interrupted: true })])).toContain('level 1')
  })

  it('rejects facts that never arrived and were not counted as dropped', () => {
    const e = levelsError([result({ factsReceived: 90, appDropped: 4 })])
    expect(e).toContain('6 facts')
  })
})

describe('runAuto', () => {
  it('does nothing when the app was not started for a stress run', async () => {
    client.stressConfig.mockResolvedValue(null)
    expect(await runAuto({} as Store, showPanel)).toBe(false)
    expect(client.stressFinish).not.toHaveBeenCalled()
  })

  it('ends the app with an error when the stress configuration cannot be read', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    client.stressConfig.mockRejectedValue(new Error('no config'))
    client.stressFinish.mockResolvedValue(undefined)
    expect(await runAuto({} as Store, showPanel)).toBe(false)
    const sent = JSON.parse(client.stressFinish.mock.calls[0]![0]) as { error: string }
    expect(sent.error).toContain('no config')
    log.mockRestore()
  })

  it('hands over an error when the core never runs, and turns the panel on', async () => {
    vi.useFakeTimers()
    client.stressConfig.mockResolvedValue({ levels: [{ factsPerSec: 1, factBytes: 1, seconds: 1 }] })
    client.stressFinish.mockClear()
    client.stressFinish.mockResolvedValue(undefined)
    showPanel.mockClear()
    const core = { state: { kind: 'Starting' } } as unknown as Store
    const done = runAuto(core, showPanel)
    await vi.advanceTimersByTimeAsync(31_000)
    expect(await done).toBe(true)
    vi.useRealTimers()
    expect(stressMode.value).toBe(true)
    expect(showPanel).not.toHaveBeenCalled()
    const sent = JSON.parse(client.stressFinish.mock.calls[0]![0]) as { error: string }
    expect(sent.error).toContain('Running')
  })
})

describe('runAuto with a core that refuses the load', () => {
  it('puts the start error in the result, which ends the app with a failure', async () => {
    vi.useFakeTimers()
    vi.stubGlobal('requestAnimationFrame', () => 1)
    vi.stubGlobal('cancelAnimationFrame', () => {})
    client.stressConfig.mockResolvedValue({ levels: [{ factsPerSec: 1, factBytes: 1, seconds: 1 }] })
    client.stressFinish.mockClear()
    client.stressFinish.mockResolvedValue(undefined)
    showPanel.mockClear()
    const core = {
      state: { kind: 'Running' },
      captureEnded: false,
      lastError: 'core refused: UNSUPPORTED',
      startSynthetic: async () => {},
      onFacts: () => () => {},
    } as unknown as Store
    const done = runAuto(core, showPanel)
    await vi.advanceTimersByTimeAsync(1000)
    expect(await done).toBe(true)
    vi.useRealTimers()
    vi.unstubAllGlobals()
    const sent = JSON.parse(client.stressFinish.mock.calls[0]![0]) as {
      levels: unknown[]
      error: string
    }
    // A result with an error is what makes the app exit with a failure code.
    expect(sent.error).toMatch(/UNSUPPORTED/)
    expect(sent.levels).toEqual([])
    // The page was opened before the load started.
    expect(showPanel).toHaveBeenCalledOnce()
  })
})

describe('realDeps start', () => {
  it('says so when the core refuses synthetic traffic', async () => {
    const core = {
      startSynthetic: async () => {},
      lastError: 'core refused: UNSUPPORTED',
    } as unknown as Parameters<typeof realDeps>[0]
    await expect(realDeps(core).start({ factsPerSec: 1, factBytes: 1, seconds: 1 })).rejects.toThrow(
      /UNSUPPORTED.*合成/,
    )
  })

  it('passes any other refusal on as it is', async () => {
    const core = {
      startSynthetic: async () => {},
      lastError: 'Error: no core',
    } as unknown as Parameters<typeof realDeps>[0]
    await expect(realDeps(core).start({ factsPerSec: 1, factBytes: 1, seconds: 1 })).rejects.toThrow(
      'Error: no core',
    )
  })
})
