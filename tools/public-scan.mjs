// Scan for this public repository: fails (exit 1) on anything that must never be published. Generic rules only,
// by shape (paths, hosts, credentials, directories that must not exist). Rules naming specific things live
// outside this repository.
//   node tools/public-scan.mjs              the tracked files of the working tree
//   node tools/public-scan.mjs --history    also every line ever added on any ref of this clone (a fresh clone: its one commit),
//                                           and every commit's author / committer / trailer email
//   node tools/public-scan.mjs --strict     the "pending" list fails too (it is only reported by default)
//   node tools/public-scan.mjs --pre-push [remote url]   git pre-push hook mode (reads the refs from stdin): only what the
//                                           push would send is scanned: added lines, new paths, commit messages, ref names; always strict
//   node tools/public-scan.mjs --text <file|->   a PR body or comment before posting it: every rule and tier, path limits
//                                           ignored, emails checked; needs the local rules
// Rules that name specific things stay out of this repository. A local rules module is loaded when the environment
// variable MMK_SCAN_RULES, or `git config mmk.scanRules`, is a path to a .mjs that exports `RULES` (same shape as below).
// "block" rules fail the build. "pending" rules are reported, not failed.
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import { resolve } from 'node:path'
import { addedLines } from './diff-added.mjs'

const prePush = process.argv.includes('--pre-push')
// --text <file|->: a pull request's body or a comment, before it is posted. Every rule, every tier, no path limits.
const textAt = process.argv.indexOf('--text')
const textMode = textAt !== -1
const strict = process.argv.includes('--strict') || prePush || textMode
const history = process.argv.includes('--history')
const SELF = 'tools/public-scan.mjs'

/** @type {{id:string, tier:'block'|'pending', re:RegExp, why:string, paths?:RegExp, notPaths?:RegExp}[]} */
const RULES = [
  {
    id: 'machine',
    tier: 'block',
    re: /[A-Za-z]:\\Users\\[^\\%<{\s]+|\/home\/[a-z]|[a-z0-9][a-z0-9-]*\.[a-z0-9-]+\.ts\.net/i,
    why: 'internal machine path, host or user name',
  },
  {
    id: 'docs-dir',
    tier: 'block',
    re: /(^|[^\w])docs[\\/]/i,
    why: 'no docs/ directory: rules live in README / CONTRIBUTING',
  },
  {
    // The e2e data generator's raw output (src-tauri/src/e2e_fixtures.rs): real names and keys. Ignored by git; a path
    // there must never be committed (a forced add). Matches a path from the root, not text that names the folder.
    id: 'fixture-raw',
    tier: 'block',
    re: /^\.fixture-raw\//,
    why: 'the e2e generator raw output (real names): never committed',
  },
  {
    id: 'extension-manual',
    tier: 'block',
    re: /(^|[^\w])(examples|sdk)[\\/]/i,
    why: 'extension manual / SDK / examples',
  },
  {
    id: 'secret-shape',
    tier: 'block',
    re: /-----BEGIN [A-Z ]*PRIVATE KEY-----|ghp_[A-Za-z0-9]{30,}|github_pat_|untrusted comment: [^\n]*secret key/i,
    why: 'looks like a credential',
  },
  // Rules in the "pending" tier are reported but only fail with --strict. None at present.
]

const gitQuiet = (...a) => {
  try {
    return execFileSync('git', a, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim()
  } catch {
    return ''
  }
}

// History lines the local rules module lists as already public before its rule existed (`<rule id>\t<file>\t<line>`):
// only --history skips them.
const historyBaseline = new Set()
let baselined = 0

// Local rules (names of private things), kept outside this repository. Required for a push to this repository itself.
const PUBLIC_REMOTE = /[/:]miaulightouch\/mmk-app(\.git)?\/?$/i
const extraPath = process.env.MMK_SCAN_RULES || gitQuiet('config', '--get', 'mmk.scanRules')
if (extraPath) {
  try {
    const mod = await import(pathToFileURL(resolve(extraPath)).href)
    RULES.push(...mod.RULES)
    for (const k of mod.HISTORY_BASELINE ?? []) historyBaseline.add(k)
  } catch (e) {
    console.error(`public-scan: cannot load rules from ${extraPath}: ${e.message}`)
    process.exit(2)
  }
} else if (textMode) {
  console.error('public-scan: --text needs the local rules (MMK_SCAN_RULES / git config mmk.scanRules). See CONTRIBUTING.md.')
  process.exit(1)
} else if (prePush) {
  // The hook passes the remote's URL: a push to this public repository itself needs the private rules, elsewhere (a fork)
  // the generic rules are enough.
  const url = process.argv[process.argv.indexOf('--pre-push') + 1] ?? ''
  if (PUBLIC_REMOTE.test(url)) {
    console.error(
      'public-scan: no local rules (MMK_SCAN_RULES / git config mmk.scanRules): a push to this repository needs them. See CONTRIBUTING.md.',
    )
    process.exit(1)
  }
  console.error(
    'public-scan: warning: no local rules (MMK_SCAN_RULES / git config mmk.scanRules); only the generic rules ran. See CONTRIBUTING.md.',
  )
}

// Emails in commit metadata (author, committer, and every address in the message, e.g. Co-authored-by trailers): only placeholder, GitHub-noreply
// and bot addresses may appear; a personal address in a commit is public once pushed (a squash merge copies trailers).
const EMAIL_RULE = { id: 'email', tier: 'block', re: /(?!)/, why: 'personal email in commit metadata or posted text (allowed: users.noreply.github.com, noreply@github.com, noreply@anthropic.com)' }
RULES.push(EMAIL_RULE)
const EMAIL_OK = /@users\.noreply\.github\.com$|^(noreply@github\.com|noreply@anthropic\.com)$/i
// Any address-shaped text; a final alphabetic label keeps `pkg@1.2.3` out.
const EMAIL_RE = /[^\s<>@,;()'"`]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}/g
/** Check the identities and trailer emails of the commits `git log <revs>` lists. */
const BASELINE = new URL('./commit-email-baseline.txt', import.meta.url) // full hashes already public before the rule existed (history mode only)
const baseline = new Set(readFileSync(BASELINE, 'utf8').split('\n').map((l) => l.trim()).filter((l) => /^[0-9a-f]{40}$/.test(l)))
const scanCommitEmails = (revs, tag) => {
  for (const c of git('log', '--format=%H%x1f%ae%x1f%ce%x1f%B%x1e', ...revs).split('\x1e')) {
    const [full, ae, ce, body = ''] = c.trim().split('\x1f')
    if (!full || (tag === 'history' && baseline.has(full))) continue
    const h = full.slice(0, 7)
    const found = [ae, ce]
    found.push(...(body.match(EMAIL_RE) ?? [])) // the whole message: trailers (indented ones too, as in a squash body) and free text
    for (const e of new Set(found)) if (e && !EMAIL_OK.test(e)) add(EMAIL_RULE, `${tag}:${h}`, 0, e)
  }
}

const SKIP = /\.(png|ico|mp4|ttf|woff2?)$/i
const git = (...a) => execFileSync('git', a, { encoding: 'utf8', maxBuffer: 1 << 30 })

/** @type {Map<string, {file:string,line:number,text:string}[]>} */
const hits = new Map()
const add = (r, file, line, text) => {
  if (!hits.has(r.id)) hits.set(r.id, [])
  hits.get(r.id).push({ file, line, text: text.trim().slice(0, 140) })
}
const scan = (file, text, lineNo = (i) => i + 1) => {
  if (file === SELF || file === `history:${SELF}` || file === `push:${SELF}`) return
  text.split('\n').forEach((l, i) => {
    for (const r of RULES)
      if (file.startsWith('history:') && r.re.test(l) && historyBaseline.has(`${r.id}\t${file.slice(8)}\t${l.trim()}`)) baselined++
      else if (r.re.test(l) && (!r.paths || r.paths.test(file)) && (!r.notPaths || !r.notPaths.test(file)))
        add(r, file, lineNo(i), l)
  })
}

/** Everything one push would send: ref names, commit messages, new paths and added lines. */
const scanPush = () => {
  const ZERO = /^0+$/
  const revArgs = []
  for (const l of readFileSync(0, 'utf8').split('\n')) {
    const [, local, remoteRef, remote] = l.trim().split(/\s+/)
    if (!local || ZERO.test(local)) continue // deleting a ref sends no content
    for (const r of RULES) if (r.tier === 'block' && r.re.test(remoteRef)) add(r, 'ref', 0, remoteRef)
    const known = remote && !ZERO.test(remote) && gitQuiet('cat-file', '-e', `${remote}^{commit}`) === ''
    revArgs.push(known ? `${remote}..${local}` : local)
  }
  if (!revArgs.length) return
  const revs = [...new Set(revArgs), '--not', '--remotes'] // what is not already on a remote
  scanCommitEmails(revs, 'push')
  for (const m of git('log', '--format=%B%x00', ...revs).split('\0')) scan('commit-message', m, () => 0)
  // every path a pushed commit adds, changes or renames to, binary files included (they have no `+++ ` line)
  for (const f of new Set(git('log', '--format=', '--name-only', '-z', '--diff-filter=AMRC', ...revs).split('\0').filter(Boolean)))
    for (const r of RULES) if (r.tier === 'block' && r.re.test(f)) add(r, `push:${f}`, 0, `(path) ${f}`)
  for (const { file, text } of addedLines(git('log', '-p', '-U0', '--no-color', '--format=commit %h', ...revs)))
    if (file && !SKIP.test(file)) scan(`push:${file}`, text, () => 0)
}

/** Text posted outside git (a PR body, a comment): every rule regardless of its paths, and any email not allowed. */
const scanText = () => {
  const src = process.argv[textAt + 1]
  if (!src) {
    console.error('public-scan: --text needs a file, or - for stdin')
    process.exit(2)
  }
  readFileSync(src === '-' ? 0 : src, 'utf8')
    .split('\n')
    .forEach((l, i) => {
      for (const r of RULES) if (r.re.test(l)) add(r, 'text', i + 1, l)
      for (const m of l.matchAll(EMAIL_RE)) if (!EMAIL_OK.test(m[0])) add(EMAIL_RULE, 'text', i + 1, m[0])
    })
}

if (textMode) scanText()
else if (prePush) scanPush()
else
for (const f of git('ls-files', '-z').split('\0').filter(Boolean)) {
  if (f === SELF) continue
  for (const r of RULES) if (r.tier === 'block' && r.re.test(f)) add(r, f, 0, `(path) ${f}`)
  if (!SKIP.test(f)) scan(f, readFileSync(f, 'utf8'))
}

if (history) {
  scanCommitEmails(['HEAD'], 'history') // this checkout's own history: a PR is checked for its commits, other branches by their own PRs
  // Every line ever added on any ref, with the file it went into.
  for (const { file, text } of addedLines(git('log', '--all', '-p', '-U0', '--no-color', '--format=commit %h')))
    if (file && !SKIP.test(file)) scan(`history:${file}`, text, () => 0)
}

let failed = 0
for (const r of RULES) {
  const h = hits.get(r.id) ?? []
  const fatal = r.tier === 'block' || strict
  if (!h.length) continue
  if (fatal) failed += h.length
  console.log(`\n${fatal ? 'FAIL' : 'pending'} [${r.id}] ${r.why}: ${h.length}`)
  for (const x of h.slice(0, fatal ? 50 : 5)) console.log(`  ${x.file}${x.line ? `:${x.line}` : ''}  ${x.text}`)
  if (h.length > (fatal ? 50 : 5)) console.log(`  … ${h.length - (fatal ? 50 : 5)} more`)
}
if (baselined) console.log(`\n(${baselined} history line(s) skipped: listed by the local rules as public before their rule)`)
console.log(failed ? `\npublic-scan: ${failed} hit(s)` : '\npublic-scan: clean')
process.exit(failed ? 1 : 0)
