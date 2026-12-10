// Runs on `npm install` (the `prepare` script): switches on the repository's git hooks in this clone
// (core.hooksPath is local git config, so a fresh clone has none). Does nothing outside a git checkout or when
// the hook is already on; never fails an install.
import { execFileSync } from 'node:child_process'
import { existsSync } from 'node:fs'

const git = (...a) => execFileSync('git', a, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim()
// `git config --get` exits 1 when the key is unset
const current = () => {
  try {
    return git('config', '--get', 'core.hooksPath')
  } catch {
    return ''
  }
}
try {
  const top = git('rev-parse', '--show-toplevel')
  if (existsSync(`${top}/.githooks/pre-push`) && current() !== '.githooks') {
    git('config', 'core.hooksPath', '.githooks')
    console.log('git hooks enabled (core.hooksPath=.githooks)')
  }
} catch {
  // not a git checkout, or git missing: nothing to enable
}
