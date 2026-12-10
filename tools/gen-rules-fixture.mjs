// The fake backend's `progress_now` (src/dev/progress-now.json): the samples (src/dev/progress.ts) written to
// src/dev/rules-input.json, and what the app's own rules (src-tauri/src/rules.rs) make of them. Run after changing
// either: `npm run fixture:rules`. A test on each side fails while a file is out of date.
import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url))
const { rulesInput } = await import('../src/dev/progress.ts')
writeFileSync(`${root}src/dev/rules-input.json`, JSON.stringify(rulesInput(), null, 2) + '\n')
execFileSync(
  'cargo',
  ['test', '-q', '-p', 'mmk', '--lib', '--', '--ignored', '--exact', 'rules::fixture::write_progress_now'],
  { cwd: `${root}src-tauri`, stdio: 'inherit' },
)
