// Runs public-scan.mjs --pre-push against throwaway repositories: which commit messages and identities it accepts.
//   node --test tools/public-scan-emails.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const script = resolve(import.meta.dirname, 'public-scan.mjs')
const OK_AUTHOR = '1+someone@users.noreply.github.com'

const repo = mkdtempSync(join(tmpdir(), 'emails-'))
const git = (...a) => execFileSync('git', ['-C', repo, ...a], { encoding: 'utf8' }).trim()
git('init', '-q')
git('config', 'user.name', 't')
git('config', 'user.email', OK_AUTHOR)
writeFileSync(join(repo, 'a'), 'a')
git('add', 'a')
git('commit', '-qm', 'base')
const base = git('rev-parse', 'HEAD')

/** Commit `message` (as `email`) on top of base, then run the pre-push check on exactly that commit. */
const push = (message, email = OK_AUTHOR) => {
  git('reset', '-q', '--hard', base)
  git('-c', `user.email=${email}`, 'commit', '-q', '--allow-empty', '-m', message)
  const tip = git('rev-parse', 'HEAD')
  const r = spawnSync('node', [script, '--pre-push'], {
    cwd: repo,
    input: `refs/heads/t ${tip} refs/heads/t ${base}\n`,
    encoding: 'utf8',
  })
  last = r
  return r.status
}
let last
/** Refused for the right reason: exit 1 and the email rule in the output, not a crash. */
const refused = (message, email) => {
  assert.equal(push(message, email), 1)
  assert.match(last.stdout, /personal email/)
}

test('allowed addresses pass', () => {
  assert.equal(push('ok\n\nCo-Authored-By: Claude <noreply@anthropic.com>\nCo-authored-by: M <1+m@users.noreply.github.com>'), 0)
  assert.equal(push('web merge', 'noreply@github.com'), 0)
})
test('a personal or placeholder author is refused', () => {
  refused('x', 'person@gmail.com')
  refused('x', 'someone@example.com')
})
test('a trailer at line start is refused', () => {
  refused('x\n\nCo-authored-by: Bob <bob@corp.com>')
})
test('an indented trailer (squash body) is refused', () => {
  refused('squash\n\n* a\n  Co-authored-by: Bob <bob@corp.com>')
})
test('an address in free text is refused', () => {
  refused('mail carol@corp.example about it')
})
test('package@version strings are not addresses', () => {
  assert.equal(push('bump serde@1.0.5 and @types/node@22, see a@b'), 0)
})
