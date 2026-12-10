// Claude Code PreToolUse hook (.claude/settings.json): refuses a shell command that would post text to the public
// mmk-app repository (PR / issue title, body, comment, review) without tools/gh-public.mjs, which scans it first.
// Reads the hook's JSON on stdin; exit 2 = refused (stderr tells the session why), exit 0 = allowed.
// A second copy is kept in the other repository's tools/ for sessions started there; a third user means one package.
// Not a sandbox: a command that hides gh (a variable, an alias, a script file) gets through. It catches the plain
// `gh api` / `gh pr` / `gh issue` / `curl` lines sessions actually write.
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const PUBLIC = /miaulightouch\/mmk-app(?![\w-])/i
const WRAPPER = /gh-public\.mjs/

const originIsPublic = (cwd) => {
  try {
    return PUBLIC.test(
      execFileSync('git', ['-C', cwd, 'remote', 'get-url', 'origin'], {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
      }),
    )
  } catch {
    return false
  }
}

/** Why `command` (run in `cwd`) is refused, or '' when it is allowed. */
export const refusal = (command, cwd) => {
  const here = originIsPublic(cwd)
  // One shell command at a time; a segment that runs the wrapper is allowed.
  for (const seg of command.split(/&&|\|\||[;|\n]/)) {
    if (WRAPPER.test(seg)) continue
    const s = seg.trim()
    const toPublic = PUBLIC.test(s) || (here && !/(\s--repo\b|\s-R\s)/.test(s))
    if (/\bgh\s+api\b/.test(s)) {
      const writes =
        /\s(-X|--method)[\s=]*(POST|PATCH|PUT)\b/i.test(s) || /\s(-f|-F|--field|--raw-field|--input)[\s=]/.test(s)
      const named = PUBLIC.test(s) || (here && /\{owner\}\/\{repo\}/.test(s))
      if (writes && named && /(pulls|issues)\b/.test(s)) return 'gh api writing to mmk-app pulls/issues'
    } else if (/\bgh\s+(pr\s+(create|edit|comment|review)|issue\s+(create|edit|comment))\b/.test(s) && toPublic) {
      return 'gh pr/issue text to mmk-app'
    } else if (
      /\bcurl\b/.test(s) &&
      /api\.github\.com\/repos\/miaulightouch\/mmk-app\//i.test(s) &&
      /\s(-X\s*(POST|PATCH|PUT)|-d|--data\S*)[\s=]/i.test(s)
    ) {
      return 'curl writing to mmk-app'
    }
  }
  return ''
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  let input
  try {
    input = JSON.parse(readFileSync(0, 'utf8'))
  } catch {
    process.exit(0) // not a hook call
  }
  const command = input?.tool_input?.command
  if (input?.tool_name !== 'Bash' || typeof command !== 'string') process.exit(0)
  const why = refusal(command, input.cwd || process.cwd())
  if (why) {
    console.error(
      `Refused (${why}): text posted to the public mmk-app repository must go through ` +
        '`node <mmk-app>/tools/gh-public.mjs <the same gh arguments>`, which scans it with the local rules first ' +
        '(see mmk-app CONTRIBUTING.md). Run the same call through it.',
    )
    process.exit(2)
  }
}
