import type { LevelResult } from './stress'

/**
 * The error of a run, or an empty string if every level finished cleanly: it
 * ended, was not interrupted, and every fact that did not arrive is accounted
 * for by a counted drop.
 */
export function levelsError(results: LevelResult[]): string {
  for (const [i, r] of results.entries()) {
    if (!r.ended || r.interrupted) return `level ${i} did not finish cleanly`
    const lost = r.factsExpected - r.factsReceived - r.appDropped - r.coreFactsDropped
    if (lost !== 0) return `level ${i} has ${lost} facts that arrived or were dropped without a count`
  }
  return ''
}
