// A failure nobody handles is still a failure: `report(where)` is the handler for a call whose result nobody awaits.
// It says what failed in the console, and keeps the last few for the status bar to show when the user asked for the
// action (`show`); a background read that failed is only logged.
import { shallowRef } from 'vue'
import { host } from '@/lib/i18n'

/** `told`: by the backend (`problem` events, the `problems` command), not found by this page. */
export type Problem = { where: string; message: string; at: number; told?: true }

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

/** What the backend tells of a problem: `where` its kind, `message` a backend text (see `host`). */
export type Told = { where: string; message: unknown }

/** Asks for the backend's problems standing that are under way: each keeps the `problem` and `problem-gone` events heard
 * meanwhile, to apply again over what it is answered (an answer may be older than an event heard before it comes). */
const asking = new Set<(() => void)[]>()

function heard(apply: () => void) {
  apply()
  for (const later of asking) later.push(apply)
}

/** A failure the backend tells (`problem` event): kept for the status bar like a shown `report`. Told again while it
 * lasts, it stays one entry (the newest), so it does not push the others out. */
export function showProblem(p: Told) {
  heard(() => {
    const shown: Problem = { where: p.where, message: host(p.message), at: Date.now(), told: true }
    problems.value = [...problems.value.filter((x) => x.where !== p.where), shown].slice(-KEEP)
  })
}

/** A failure the backend told is over (`problem-gone`, with its key): its entry goes. */
export function problemGone(where: string) {
  heard(() => (problems.value = problems.value.filter((x) => x.where !== where)))
}

/** The backend's problems standing now, for a page that starts or comes back: those it told before and that are over
 * meanwhile (their `problem-gone` came to no one) go, the others are shown. What this page found itself (`report`)
 * stays. */
export function showStanding(standing: Told[]) {
  const now = Date.now()
  const told: Problem[] = standing.map((p) => ({ where: p.where, message: host(p.message), at: now, told: true }))
  problems.value = [...problems.value.filter((x) => !x.told), ...told].slice(-KEEP)
}

/** Ask the backend for the problems standing (`ask`: the `problems` command) and show them ([`showStanding`]), with
 * what was heard while asking applied again after. */
export async function askStanding(ask: () => Promise<Told[]>) {
  const later: (() => void)[] = []
  asking.add(later)
  try {
    showStanding(await ask())
    for (const apply of later) apply()
  } catch (e) {
    report('problems')(e)
  } finally {
    asking.delete(later)
  }
}

/** The status bar's problems from the backend, from a page's start: those told and over as they come (`problem`,
 * `problem-gone`), those standing when it starts, and again when it was away (`problems-missed`: a viewer's connection
 * came back, lib/web.ts). */
export async function watchProblems(
  listen: <T>(event: string, cb: (payload: T) => void) => Promise<unknown>,
  ask: () => Promise<Told[]>,
) {
  await Promise.all([
    listen<Told>('problem', showProblem),
    listen<string>('problem-gone', problemGone),
    listen('problems-missed', () => void askStanding(ask)),
  ])
  await askStanding(ask)
}

export function dismissProblems() {
  problems.value = []
}
