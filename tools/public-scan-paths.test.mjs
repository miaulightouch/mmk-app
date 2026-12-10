// Runs public-scan.mjs on throwaway repositories whose file names are not plain ASCII (git C-quotes them in diffs).
//   node --test tools/public-scan-paths.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'

const script = resolve(import.meta.dirname, 'public-scan.mjs')
// No local rules from the machine running the tests (global or system git config).
const env = { ...process.env, MMK_SCAN_RULES: '', GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' }

const repoWith = (files) => {
  const repo = mkdtempSync(join(tmpdir(), 'paths-'))
  const git = (...a) => execFileSync('git', ['-C', repo, ...a], { encoding: 'utf8' }).trim()
  git('init', '-q')
  git('config', 'user.name', 't')
  git('config', 'user.email', '1+t@users.noreply.github.com')
  git('config', 'core.hooksPath', '/dev/null')
  writeFileSync(join(repo, 'a'), 'a')
  git('add', 'a')
  git('commit', '-qm', 'base')
  const base = git('rev-parse', 'HEAD')
  for (const [f, text] of Object.entries(files)) {
    mkdirSync(dirname(join(repo, f)), { recursive: true })
    writeFileSync(join(repo, f), text)
    git('add', '-f', f)
  }
  git('commit', '-qm', 'c')
  return { repo, base, tip: git('rev-parse', 'HEAD') }
}
const run = (repo, args, input) => spawnSync('node', [script, ...args], { cwd: repo, input, encoding: 'utf8', env })

// Strings that trip the generic rules, built here so this file does not trip them itself:
// a home directory path ("machine") and a docs directory in a path ("docs-dir").
const HOME = ['', 'home', 'someone'].join('/')
const DOCS_FILE = ['do' + 'cs', '日本語.txt'].join('/')
const FILES = { '中文 名.txt': `ok\nsee ${HOME}/x\n`, [DOCS_FILE]: 'x\n', 'plain.txt': 'fine\n' }
const esc = (t) => t.replace(/[.*+?^${}()|[\]\\/]/g, '\\$&')

test('pre-push: a hit in a non-ASCII-named file is found and named', () => {
  const { repo, base, tip } = repoWith(FILES)
  const r = run(repo, ['--pre-push'], `refs/heads/t ${tip} refs/heads/t ${base}\n`)
  assert.equal(r.status, 1)
  assert.match(r.stdout, new RegExp(`push:中文 名\\.txt +see ${esc(HOME)}`))
  assert.match(r.stdout, new RegExp(`\\(path\\) ${esc(DOCS_FILE)}`))
  assert.doesNotMatch(r.stdout, /plain\.txt/)
})
test('--history: the same hits are found in history', () => {
  const { repo } = repoWith(FILES)
  const r = run(repo, ['--history'], '')
  assert.equal(r.status, 1)
  assert.match(r.stdout, new RegExp(`history:中文 名\\.txt +see ${esc(HOME)}`))
})
test('an added line starting with "++ " is scanned, not taken for a file header', () => {
  const { repo, base, tip } = repoWith({ 'n.txt': `++ header-looking\n${HOME}\n` })
  const r = run(repo, ['--pre-push'], `refs/heads/t ${tip} refs/heads/t ${base}\n`)
  assert.equal(r.status, 1)
  assert.match(r.stdout, new RegExp(`push:n\\.txt +${esc(HOME)}`))
})

// A removed "-- x" line followed by an added "++ y" line shows as "--- x" / "+++ y" in a -U0 diff, the shape of a file
// header. Reading by the hunk's counts keeps them content, so the lines after them are still scanned.
const headerLookalike = () => {
  const { repo, tip: first } = repoWith({ 'f.txt': '-- old\nkeep\n' })
  const git = (...a) => execFileSync('git', ['-C', repo, ...a], { encoding: 'utf8' }).trim()
  writeFileSync(join(repo, 'f.txt'), `++ new\nsee ${HOME}/x\nkeep\n`)
  git('commit', '-qam', 'add')
  const tip = git('rev-parse', 'HEAD')
  writeFileSync(join(repo, 'f.txt'), 'keep\n')
  git('commit', '-qam', 'drop')
  return { repo, first, tip }
}
test('--history: lines after a removed "-- " and an added "++ " line are scanned', () => {
  const { repo } = headerLookalike()
  const r = run(repo, ['--history'], '')
  assert.equal(r.status, 1, r.stdout)
  assert.match(r.stdout, new RegExp(`history:f\\.txt +see ${esc(HOME)}`))
})
test('pre-push: the same commit is refused', () => {
  const { repo, first, tip } = headerLookalike()
  const r = run(repo, ['--pre-push'], `refs/heads/t ${tip} refs/heads/t ${first}\n`)
  assert.equal(r.status, 1, r.stdout)
  assert.match(r.stdout, new RegExp(`push:f\\.txt +see ${esc(HOME)}`))
})
test('pre-push: a new binary file is checked by its path (a binary diff has no "+++ " line)', () => {
  const { repo, base, tip } = repoWith({ [['do' + 'cs', 'p.png'].join('/')]: Buffer.from([0, 1, 2, 0]) })
  const r = run(repo, ['--pre-push'], `refs/heads/t ${tip} refs/heads/t ${base}\n`)
  assert.equal(r.status, 1, r.stdout)
  assert.match(r.stdout, /\(path\) do.s\/p\.png/)
})

test('pre-push to this repository with no local rules is refused; to a fork it only warns', () => {
  const { repo, base, tip } = repoWith({ 'ok.txt': 'fine\n' })
  const input = `refs/heads/t ${tip} refs/heads/t ${base}\n`
  const own = spawnSync('node', [script, '--pre-push', 'https://github.com/miaulightouch/mmk-app.git'], { cwd: repo, input, encoding: 'utf8', env })
  assert.equal(own.status, 1)
  assert.match(own.stderr, /a push to this repository needs them/)
  const fork = spawnSync('node', [script, '--pre-push', 'git@github.com:someone/mmk-app-fork.git'], { cwd: repo, input, encoding: 'utf8', env })
  assert.equal(fork.status, 0, fork.stdout)
  assert.match(fork.stderr, /warning: no local rules/)
})

// --text: a PR body or comment, before posting.
test('--text applies every rule and tier with no path limits, checks emails, and needs the local rules', () => {
  const dir = mkdtempSync(join(tmpdir(), 'text-'))
  const rules = join(dir, 'rules.mjs')
  writeFileSync(rules, 'export const RULES = [{ id: "keys", tier: "pending", re: /\\b[1-9]\\d{8,9}\\b/, paths: /^meter\\//, why: "k" }]\n')
  const body = join(dir, 'body.md')
  writeFileSync(body, `fine\nitem 123456789 here\nby someone@gmail.com, ok noreply@anthropic.com\nsee ${HOME}/x\n`)
  const r = spawnSync('node', [script, '--text', body], { cwd: dir, encoding: 'utf8', env: { ...env, MMK_SCAN_RULES: rules } })
  assert.equal(r.status, 1, r.stdout)
  assert.match(r.stdout, /FAIL \[keys\][^]*text:2 +item 123456789/)
  assert.match(r.stdout, /FAIL \[email\][^]*text:3 +someone@gmail\.com/)
  assert.match(r.stdout, /FAIL \[email\][^\n]*: 1\n/) // the allowed address is not a hit
  assert.match(r.stdout, /FAIL \[machine\][^]*text:4/)
  const piped = spawnSync('node', [script, '--text', '-'], { cwd: dir, input: 'nothing to see\n', encoding: 'utf8', env: { ...env, MMK_SCAN_RULES: rules } })
  assert.equal(piped.status, 0, piped.stdout)
  assert.match(piped.stdout, /public-scan: clean/)
  const none = spawnSync('node', [script, '--text', body], { cwd: dir, encoding: 'utf8', env })
  assert.equal(none.status, 1)
  assert.match(none.stderr, /--text needs the local rules/)
})

test('--history skips a line the local rules list in HISTORY_BASELINE; the same line in the working tree still fails', () => {
  const { repo } = repoWith({ 'f.txt': 'NAME_X here\n' })
  const rules = join(repo, '..', `rules-${Date.now()}.mjs`)
  writeFileSync(rules, 'export const RULES = [{ id: "n", tier: "block", re: /NAME_X/, why: "n" }]\nexport const HISTORY_BASELINE = new Set(["n\\tf.txt\\tNAME_X here"])\n')
  const e = { ...env, MMK_SCAN_RULES: rules }
  const kept = spawnSync('node', [script, '--history'], { cwd: repo, encoding: 'utf8', env: e })
  assert.equal(kept.status, 1, kept.stdout)
  assert.match(kept.stdout, /FAIL \[n\][^]*\n {2}f\.txt:1 /)
  assert.match(kept.stdout, /1 history line\(s\) skipped/)
  execFileSync('git', ['-C', repo, 'rm', '-q', 'f.txt'])
  execFileSync('git', ['-C', repo, 'commit', '-qm', 'gone'])
  const gone = spawnSync('node', [script, '--history'], { cwd: repo, encoding: 'utf8', env: e })
  assert.equal(gone.status, 0, gone.stdout)
})
test('a committed file of the e2e generator raw output is refused by its path, and the folder named in text is not', () => {
  const raw = ['.fixture-raw', '1.json'].join('/')
  const { repo, base, tip } = repoWith({ [raw]: '{}\n', 'note.txt': `see ${['', '.fixture-raw', ''].join('/')} for the raw files\n` })
  const r = run(repo, ['--pre-push'], `refs/heads/t ${tip} refs/heads/t ${base}\n`)
  assert.equal(r.status, 1, r.stdout)
  assert.match(r.stdout, new RegExp(`\\(path\\) ${esc(raw)}`))
  assert.doesNotMatch(r.stdout, /note\.txt/)
  const full = run(repo, [], '')
  assert.equal(full.status, 1, full.stdout)
  assert.match(full.stdout, new RegExp(`\\(path\\) ${esc(raw)}`))
})
