// Scan for this public repository: fails (exit 1) on anything that must never be published. Generic rules only,
// by shape (paths, hosts, credentials, directories that must not exist). Rules naming specific things live
// outside this repository.
//   node tools/public-scan.mjs              the tracked files of the working tree
//   node tools/public-scan.mjs --history    also every line ever added on any ref of this clone (a fresh clone: its one commit)
//   node tools/public-scan.mjs --strict     the "pending" list fails too (it is only reported by default)
// "block" rules fail the build. "pending" rules are reported, not failed.
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'

const strict = process.argv.includes('--strict')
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

const SKIP = /\.(png|ico|mp4|ttf|woff2?)$/i
const git = (...a) => execFileSync('git', a, { encoding: 'utf8', maxBuffer: 1 << 30 })

/** @type {Map<string, {file:string,line:number,text:string}[]>} */
const hits = new Map()
const add = (r, file, line, text) => {
  if (!hits.has(r.id)) hits.set(r.id, [])
  hits.get(r.id).push({ file, line, text: text.trim().slice(0, 140) })
}
const scan = (file, text, lineNo = (i) => i + 1) => {
  if (file === SELF || file === `history:${SELF}`) return
  text.split('\n').forEach((l, i) => {
    for (const r of RULES)
      if (r.re.test(l) && (!r.paths || r.paths.test(file)) && (!r.notPaths || !r.notPaths.test(file)))
        add(r, file, lineNo(i), l)
  })
}

for (const f of git('ls-files', '-z').split('\0').filter(Boolean)) {
  if (f === SELF) continue
  for (const r of RULES) if (r.tier === 'block' && r.re.test(f)) add(r, f, 0, `(path) ${f}`)
  if (!SKIP.test(f)) scan(f, readFileSync(f, 'utf8'))
}

if (history) {
  // Every line ever added on any ref, with the file it went into.
  let file = ''
  for (const l of git('log', '--all', '-p', '-U0', '--no-color', '--format=@@commit %h').split('\n')) {
    if (l.startsWith('+++ b/')) file = l.slice(6)
    else if (l.startsWith('+') && !l.startsWith('+++') && file && !SKIP.test(file))
      scan(`history:${file}`, l.slice(1), () => 0)
  }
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
console.log(failed ? `\npublic-scan: ${failed} hit(s)` : '\npublic-scan: clean')
process.exit(failed ? 1 : 0)
