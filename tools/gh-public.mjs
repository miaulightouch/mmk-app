// Runs `gh`, but first scans every text a call would post to this public repository (PR and issue titles, bodies,
// comments, reviews) with `public-scan.mjs --text`, all rules and tiers. A hit, or no local rules, and nothing is sent.
//   node tools/gh-public.mjs api -X PATCH repos/miaulightouch/mmk-app/pulls/12 -F body=@body.md
//   node tools/gh-public.mjs api repos/miaulightouch/mmk-app/issues/12/comments -F body=@c.md
//   node tools/gh-public.mjs pr create --title … --body-file body.md      (also pr edit / comment / review, issue …)
// Calls that send no text to this repository (reads, other repositories) go to `gh` unchanged.
// GH_BIN overrides the gh executable (tests).
import { execFileSync, spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

export const PUBLIC_REPO = /^miaulightouch\/mmk-app$/i
const SCAN = fileURLToPath(new URL('./public-scan.mjs', import.meta.url))

/** owner/name of the repository a git directory's `origin` points at ('' when unknown). */
const originRepo = (cwd) => {
  try {
    const url = execFileSync('git', ['-C', cwd, 'remote', 'get-url', 'origin'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim()
    return url.match(/[/:]([^/:]+\/[^/]+?)(?:\.git)?\/?$/)?.[1] ?? ''
  } catch {
    return ''
  }
}

// gh api flags that take a value (the rest are switches).
const API_VALUE = new Set([
  '-X',
  '--method',
  '-f',
  '--raw-field',
  '-F',
  '--field',
  '--input',
  '-H',
  '--header',
  '--jq',
  '-q',
  '--template',
  '-t',
  '--hostname',
  '--cache',
  '-p',
  '--preview',
])
// gh pr / issue flags that take a value; the text ones are read.
const PR_VALUE = new Set([
  '-R',
  '--repo',
  '-t',
  '--title',
  '-b',
  '--body',
  '-F',
  '--body-file',
  '-B',
  '--base',
  '-H',
  '--head',
  '-a',
  '--assignee',
  '-l',
  '--label',
  '-m',
  '--milestone',
  '-p',
  '--project',
  '-r',
  '--reviewer',
  '--add-assignee',
  '--remove-assignee',
  '--add-label',
  '--remove-label',
  '--add-project',
  '--remove-project',
  '--add-reviewer',
  '--remove-reviewer',
  '-T',
  '--template',
  '--json',
  '-q',
  '--jq',
])
const TEXT_SUBCOMMANDS = {
  pr: new Set(['create', 'edit', 'comment', 'review']),
  issue: new Set(['create', 'edit', 'comment']),
}

/** Every string inside a JSON value. */
const strings = (v) =>
  typeof v === 'string' ? [v] : v && typeof v === 'object' ? Object.values(v).flatMap(strings) : []

/**
 * What a gh call would post to the public repository: { target, texts }, target '' when it posts nothing there.
 * `read(path)` reads a file ('-' = stdin).
 */
export const plan = (args, { cwd, read }) => {
  const [cmd, sub] = args
  if (cmd === 'api') {
    let method = ''
    let endpoint = ''
    const texts = []
    let fields = 0
    for (let i = 1; i < args.length; i++) {
      const a = args[i]
      const [flag, inline] =
        a.startsWith('--') && a.includes('=')
          ? [a.slice(0, a.indexOf('=')), a.slice(a.indexOf('=') + 1)]
          : [a, undefined]
      if (API_VALUE.has(flag)) {
        const v = inline ?? args[++i] ?? ''
        if (flag === '-X' || flag === '--method') method = v.toUpperCase()
        else if (flag === '-f' || flag === '--raw-field') {
          fields++
          texts.push(v.slice(v.indexOf('=') + 1))
        } else if (flag === '-F' || flag === '--field') {
          fields++
          const val = v.slice(v.indexOf('=') + 1)
          texts.push(val.startsWith('@') ? read(val.slice(1)) : val)
        } else if (flag === '--input') {
          fields++
          const raw = read(v)
          try {
            texts.push(...strings(JSON.parse(raw)))
          } catch {
            texts.push(raw)
          }
        }
      } else if (!a.startsWith('-') && !endpoint) endpoint = a
    }
    if (!method) method = fields ? 'POST' : 'GET'
    if (method === 'GET' || method === 'HEAD') return { target: '', texts: [] }
    const local = originRepo(cwd)
    const path = endpoint.replace(/^\//, '').replace('{owner}/{repo}', local)
    const repo = path.match(/^repos\/([^/]+\/[^/]+)\//)?.[1] ?? ''
    return PUBLIC_REPO.test(repo) ? { target: repo, texts } : { target: '', texts: [] }
  }
  if (TEXT_SUBCOMMANDS[cmd]?.has(sub)) {
    let repo = ''
    const texts = []
    for (let i = 2; i < args.length; i++) {
      const a = args[i]
      const [flag, inline] =
        a.startsWith('--') && a.includes('=')
          ? [a.slice(0, a.indexOf('=')), a.slice(a.indexOf('=') + 1)]
          : [a, undefined]
      if (!PR_VALUE.has(flag)) continue
      const v = inline ?? args[++i] ?? ''
      if (flag === '-R' || flag === '--repo') repo = v.replace(/^https?:\/\/github\.com\//, '').replace(/\.git$/, '')
      else if (flag === '-t' || flag === '--title' || flag === '-b' || flag === '--body') texts.push(v)
      else if (flag === '-F' || flag === '--body-file') texts.push(read(v))
    }
    repo ||= originRepo(cwd)
    return PUBLIC_REPO.test(repo) ? { target: repo, texts } : { target: '', texts: [] }
  }
  return { target: '', texts: [] }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2)
  let stdin = null
  const read = (p) => {
    if (p === '-') return (stdin ??= readFileSync(0, 'utf8'))
    return readFileSync(p, 'utf8')
  }
  let p
  try {
    p = plan(args, { cwd: process.cwd(), read })
  } catch (e) {
    console.error(`gh-public: cannot read what the call would send: ${e.message}`)
    process.exit(2)
  }
  if (p.target) {
    const r = spawnSync('node', [SCAN, '--text', '-'], { input: p.texts.join('\n'), encoding: 'utf8' })
    if (r.status !== 0) {
      process.stdout.write(r.stdout)
      process.stderr.write(r.stderr)
      console.error(`gh-public: not sent to ${p.target}; fix the text above and run again.`)
      process.exit(1)
    }
  }
  const gh = spawnSync(process.env.GH_BIN || 'gh', args, {
    stdio: [stdin === null ? 'inherit' : 'pipe', 'inherit', 'inherit'],
    input: stdin ?? undefined,
  })
  if (gh.error) {
    console.error(`gh-public: cannot run gh: ${gh.error.message}`)
    process.exit(2)
  }
  process.exit(gh.status ?? 1)
}
