// A failure nobody handles is still a failure: `report(where)` is the handler for a call whose result nobody awaits.
// It says what failed in the console, and keeps the last few for the status bar to show when the user asked for the
// action (`show`); a background read that failed is only logged.
import { shallowRef } from 'vue'
import { host } from '@/lib/i18n'

export type Problem = { where: string; message: string; at: number }

/** The failures shown in the status bar (newest last). */
export const problems = shallowRef<Problem[]>([])

const KEEP = 3

export function messageOf(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

/** A handler for `.catch`: logs `where` and the error; with `show`, the status bar shows it too. */
export function report(where: string, opts: { show?: boolean } = {}): (e: unknown) => undefined {
  return (e) => {
    console.warn(`[mmk] ${where}:`, e)
    if (opts.show) problems.value = [...problems.value, { where, message: messageOf(e), at: Date.now() }].slice(-KEEP)
    return undefined
  }
}

/** A failure the backend tells (`problem` event: `where` its kind, `message` a backend text, see `host`): kept for the
 * status bar like a shown `report`. Told again while it lasts, it stays one entry (the newest), so it does not push
 * the others out. */
export function showProblem(p: { where: string; message: unknown }) {
  const shown = { where: p.where, message: host(p.message), at: Date.now() }
  problems.value = [...problems.value.filter((x) => x.where !== p.where), shown].slice(-KEEP)
}

/** A failure the backend told is over (`problem-gone`, with its key): its entry goes. */
export function problemGone(where: string) {
  problems.value = problems.value.filter((x) => x.where !== where)
}

export function dismissProblems() {
  problems.value = []
}
