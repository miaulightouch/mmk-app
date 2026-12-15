import * as client from './client'

/** What the clock needs from the page and the app. */
export interface ClockDeps {
  /** The page's monotonic clock in ms (`performance.now()`). */
  now(): number
  /** The app's monotonic clock in ns, as a decimal string. */
  read(): Promise<string>
}

/**
 * Lines the page clock up with the app's monotonic clock, so a time stamped
 * by the app can be compared with a time taken in the page. Neither clock can
 * step, so the offset between them only drifts slowly; recalibrating now and
 * then removes the drift, and any jump (such as a wake from sleep).
 */
export function createClock(deps: ClockDeps) {
  const toNs = (ms: number) => BigInt(Math.round(ms * 1_000_000))
  let offsetNs = 0n
  return {
    /** Reads the app clock once and assumes it was read midway through the call. */
    async calibrate(): Promise<void> {
      const t0 = deps.now()
      const app = BigInt(await deps.read())
      const t1 = deps.now()
      offsetNs = app - toNs((t0 + t1) / 2)
    },
    /** The app's clock now, in ns, as far as the page can tell. */
    appMonoNowNs(): bigint {
      return toNs(deps.now()) + offsetNs
    },
    offsetNs: () => offsetNs,
  }
}

/** The page's clock, calibrated against the app. */
export const clock = createClock({
  now: () => performance.now(),
  read: () => client.appClock(),
})
