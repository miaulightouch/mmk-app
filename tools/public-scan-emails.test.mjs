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
  return r.status
}

test('allowed addresses pass', () => {
  assert.equal(push('ok\n\nCo-Authored-By: Claude <noreply@anthropic.com>\nCo-authored-by: M <1+m@users.noreply.github.com>'), 0)
  assert.equal(push('web merge', 'noreply@github.com'), 0)
})
test('a personal or placeholder author is refused', () => {
  assert.equal(push('x', 'person@gmail.com'), 1)
  assert.equal(push('x', 'someone@example.com'), 1)
})
test('a trailer at line start is refused', () => {
  assert.equal(push('x\n\nCo-authored-by: Bob <bob@corp.com>'), 1)
})
test('an indented trailer (squash body) is refused', () => {
  assert.equal(push('squash\n\n* a\n  Co-authored-by: Bob <bob@corp.com>'), 1)
})
test('an address in free text is refused', () => {
  assert.equal(push('mail carol@corp.example about it'), 1)
})
test('package@version strings are not addresses', () => {
  assert.equal(push('bump serde@1.0.5 and @types/node@22, see a@b'), 0)
})
