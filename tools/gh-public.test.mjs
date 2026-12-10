// node --test tools/gh-public.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { chmodSync, existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { refusal } from './gh-guard.mjs'

const wrapper = resolve(import.meta.dirname, 'gh-public.mjs')
const guard = resolve(import.meta.dirname, 'gh-guard.mjs')
// A machine path, built here so this file does not trip the rule itself.
const MACHINE = ['', 'home', 'someone', 'x'].join('/')

/** A clone-like directory whose origin is `origin`, a stub gh that logs its arguments, and a local rules file. */
const setup = (origin = 'https://github.com/miaulightouch/mmk-app.git') => {
  const dir = mkdtempSync(join(tmpdir(), 'ghp-'))
  execFileSync('git', ['-C', dir, 'init', '-q'])
  execFileSync('git', ['-C', dir, 'remote', 'add', 'origin', origin])
  const log = join(dir, 'gh.log')
  const gh = join(dir, 'gh')
  writeFileSync(gh, `#!/bin/sh\nprintf '%s\\n' "$*" >> '${log}'\ncat > /dev/null\n`)
  chmodSync(gh, 0o755)
  const rules = join(dir, 'rules.mjs')
  writeFileSync(rules, 'export const RULES = []\n')
  const env = {
    ...process.env,
    GH_BIN: gh,
    MMK_SCAN_RULES: rules,
    GIT_CONFIG_GLOBAL: '/dev/null',
    GIT_CONFIG_NOSYSTEM: '1',
  }
  const run = (args, extra = {}) =>
    spawnSync('node', [wrapper, ...args], {
      cwd: dir,
      encoding: 'utf8',
      env: { ...env, ...extra.env },
      input: extra.input ?? '',
    })
  const sent = () => (existsSync(log) ? readFileSync(log, 'utf8') : '')
  return { dir, run, sent }
}

test('a PR body naming a machine is not sent (gh api PATCH, -F body=@file)', () => {
  const { dir, run, sent } = setup()
  writeFileSync(join(dir, 'body.md'), `Checked on ${MACHINE}/build\n`)
  const r = run(['api', '-X', 'PATCH', 'repos/miaulightouch/mmk-app/pulls/1', '-F', 'body=@body.md'])
  assert.equal(r.status, 1, r.stdout + r.stderr)
  assert.match(r.stdout, /FAIL \[machine\]/)
  assert.match(r.stderr, /not sent to miaulightouch\/mmk-app/)
  assert.equal(sent(), '')
})
test('every text path is scanned: -f, --input JSON, stdin, gh pr create/edit/comment, gh issue comment, {owner}/{repo}', () => {
  const { dir, run, sent } = setup()
  const bad = `see ${MACHINE}`
  writeFileSync(join(dir, 'in.json'), JSON.stringify({ body: bad }))
  writeFileSync(join(dir, 'b.md'), bad)
  const calls = [
    [['api', 'repos/miaulightouch/mmk-app/issues/3/comments', '-f', `body=${bad}`]],
    [['api', '--method=PATCH', 'repos/miaulightouch/mmk-app/pulls/3', '--input', 'in.json']],
    [['api', 'repos/{owner}/{repo}/pulls/3/comments', '-F', 'body=@-'], { input: bad }],
    [['pr', 'create', '--title', 'ok', '--body', bad]],
    [['pr', 'edit', '3', '--body-file', 'b.md']],
    [['pr', 'comment', '3', '-b', bad]],
    [['issue', 'comment', '3', '-R', 'miaulightouch/mmk-app', '--body', bad]],
    [['pr', 'create', '-t', bad, '-b', 'ok']],
  ]
  for (const [args, extra] of calls) {
    const r = run(args, extra)
    assert.equal(r.status, 1, `${args.join(' ')}: ${r.stdout}${r.stderr}`)
  }
  assert.equal(sent(), '')
})
test('clean text is sent with the same arguments; stdin is passed on', () => {
  const { run, sent } = setup()
  const r = run(['api', '-X', 'PATCH', 'repos/miaulightouch/mmk-app/pulls/1', '-F', 'body=@-'], {
    input: 'All fine.\n',
  })
  assert.equal(r.status, 0, r.stdout + r.stderr)
  assert.equal(sent(), 'api -X PATCH repos/miaulightouch/mmk-app/pulls/1 -F body=@-\n')
})
test('no local rules: text to mmk-app is not sent; reads and other repositories pass', () => {
  const { run, sent } = setup()
  const none = { env: { MMK_SCAN_RULES: '' } }
  const r = run(['api', '-X', 'PATCH', 'repos/miaulightouch/mmk-app/pulls/1', '-f', 'body=fine'], none)
  assert.equal(r.status, 1)
  assert.match(r.stderr, /--text needs the local rules/)
  assert.equal(sent(), '')
  assert.equal(run(['api', 'repos/miaulightouch/mmk-app/pulls/1'], none).status, 0)
  assert.equal(run(['api', '-X', 'PATCH', 'repos/someone/other/pulls/1', '-f', `body=${MACHINE}`], none).status, 0)
  assert.equal(sent().split('\n').filter(Boolean).length, 2)
})
test('gh pr in a clone of another repository is not scanned', () => {
  const { run, sent } = setup('https://github.com/someone/other.git')
  assert.equal(run(['pr', 'comment', '1', '--body', `see ${MACHINE}`]).status, 0)
  assert.match(sent(), /^pr comment 1/)
})

test('guard: refuses plain gh/curl writes of text to mmk-app, allows the wrapper and everything else', () => {
  const app = setup().dir
  const other = setup('https://github.com/someone/other.git').dir
  const refused = [
    [`gh api -X PATCH repos/miaulightouch/mmk-app/pulls/12 -F body=@/tmp/b.md --jq .number`, other],
    [`gh api repos/miaulightouch/mmk-app/issues/12/comments -f body=hi`, other],
    [`cd x && gh api --method POST repos/{owner}/{repo}/pulls -F title=t -F body=@b`, app],
    [`gh pr create --title t --body-file b.md`, app],
    [`gh pr comment 3 -R miaulightouch/mmk-app -b hi`, other],
    [`gh issue edit 3 --repo miaulightouch/mmk-app --body x`, other],
    [`curl -s -X PATCH https://api.github.com/repos/miaulightouch/mmk-app/pulls/3 -d @b.json`, other],
  ]
  for (const [c, cwd] of refused) assert.notEqual(refusal(c, cwd), '', c)
  const allowed = [
    [`node tools/gh-public.mjs api -X PATCH repos/miaulightouch/mmk-app/pulls/12 -F body=@b.md`, other],
    [`gh api repos/miaulightouch/mmk-app/pulls/12 --jq .body`, other],
    [`gh api -X PATCH repos/someone/other/pulls/12 -F body=@b.md`, other],
    [`gh pr create --title t --body-file b.md`, other],
    [`gh api -X POST repos/miaulightouch/mmk-app/actions/runs/1/rerun-failed-jobs`, other],
    [`git push origin x`, app],
  ]
  for (const [c, cwd] of allowed) assert.equal(refusal(c, cwd), '', c)
})
test('guard as a hook: exit 2 with the reason on stderr; exit 0 otherwise', () => {
  const hook = (command) =>
    spawnSync('node', [guard], {
      input: JSON.stringify({ tool_name: 'Bash', tool_input: { command }, cwd: tmpdir() }),
      encoding: 'utf8',
    })
  const r = hook('gh api -X PATCH repos/miaulightouch/mmk-app/pulls/1 -f body=x')
  assert.equal(r.status, 2)
  assert.match(r.stderr, /gh-public\.mjs/)
  assert.equal(hook('ls').status, 0)
  assert.equal(spawnSync('node', [guard], { input: JSON.stringify({ tool_name: 'Read', tool_input: {} }) }).status, 0)
})
