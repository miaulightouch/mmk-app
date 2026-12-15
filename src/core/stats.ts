export interface Percentiles {
  p50: number
  p99: number
  max: number
  n: number
}

/** Nearest-rank percentile of an ascending list. */
function rank(sorted: number[], p: number): number {
  return sorted[Math.max(0, Math.ceil((p / 100) * sorted.length) - 1)]!
}

/** p50, p99 and max of the samples; `n: 0` and NaN for none. */
export function percentiles(samples: number[]): Percentiles {
  if (samples.length === 0) return { p50: NaN, p99: NaN, max: NaN, n: 0 }
  const sorted = [...samples].sort((a, b) => a - b)
  return {
    p50: rank(sorted, 50),
    p99: rank(sorted, 99),
    max: sorted[sorted.length - 1]!,
    n: sorted.length,
  }
}

/**
 * Tracks a sequence that should count up from 0 without gaps.
 *
 * A seq that was skipped counts as missing until it shows up; when it does,
 * it counts as out of order instead.
 */
export class SeqTracker {
  private highest = -1n
  private gaps = new Set<bigint>()
  private late = 0

  observe(seq: bigint): void {
    if (seq > this.highest) {
      for (let s = this.highest + 1n; s < seq; s++) this.gaps.add(s)
      this.highest = seq
    } else if (this.gaps.delete(seq)) {
      this.late += 1
    }
    // Otherwise a repeat of a seq already seen: nothing to learn.
  }

  get missing(): bigint {
    return BigInt(this.gaps.size)
  }

  get outOfOrder(): number {
    return this.late
  }
}
