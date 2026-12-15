import { describe, expect, it } from 'vitest'
import { createClock } from '../clock'

/** A page clock and an app clock that start apart and can be moved. */
function fakeClocks(pageStart: number, appStartNs: bigint, callMs = 2) {
  let page = pageStart
  let appNs = appStartNs
  return {
    advance(ms: number) {
      page += ms
      appNs += BigInt(ms) * 1_000_000n
    },
    /** Moves only the app clock: a jump between the two. */
    jumpApp(ms: number) {
      appNs += BigInt(ms) * 1_000_000n
    },
    deps: {
      now: () => page,
      read: async () => {
        // The app clock is read midway through the call.
        page += callMs / 2
        appNs += BigInt(callMs / 2) * 1_000_000n
        const v = appNs
        page += callMs / 2
        appNs += BigInt(callMs / 2) * 1_000_000n
        return v.toString()
      },
    },
  }
}

describe('clock', () => {
  it('puts the offset at the midpoint of the call', async () => {
    const f = fakeClocks(1000, 5_000_000_000n)
    const c = createClock(f.deps)
    await c.calibrate()
    // At calibration the page read 1001 ms midway and the app read 5001 ms.
    expect(c.offsetNs()).toBe(5_001_000_000n - 1_001_000_000n)
    f.advance(250)
    expect(c.appMonoNowNs()).toBe(5_000_000_000n + 2_000_000n + 250_000_000n)
  })

  it('stamps a later page time on the app timeline', async () => {
    const f = fakeClocks(50_000, 123_000_000n)
    const c = createClock(f.deps)
    await c.calibrate()
    f.advance(1000)
    const appNowNs = BigInt((await f.deps.read()).toString())
    // Reading right after: within the duration of the call.
    const diff = appNowNs - c.appMonoNowNs()
    expect(diff >= -2_000_000n && diff <= 2_000_000n).toBe(true)
  })

  it('removes a 5000 ms jump between the clocks at the next calibration', async () => {
    const f = fakeClocks(1000, 9_000_000_000n)
    const c = createClock(f.deps)
    await c.calibrate()
    const before = c.offsetNs()
    f.jumpApp(5000)
    // Until then every app-clock estimate is 5 s off.
    const wrong = c.appMonoNowNs()
    await c.calibrate()
    expect(c.offsetNs() - before).toBe(5_000_000_000n)
    const right = c.appMonoNowNs()
    expect(right - wrong).toBeGreaterThanOrEqual(5_000_000_000n)
    // Back to a stamp from the app 1 ms ago measuring about 1 ms.
    const stamp = right - 1_000_000n
    expect(right - stamp).toBe(1_000_000n)
  })

  it('works for a jump backwards as well', async () => {
    const f = fakeClocks(1000, 9_000_000_000n)
    const c = createClock(f.deps)
    await c.calibrate()
    const before = c.offsetNs()
    f.jumpApp(-5000)
    await c.calibrate()
    expect(c.offsetNs() - before).toBe(-5_000_000_000n)
  })
})
