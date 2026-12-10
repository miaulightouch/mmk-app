// Reads `git log -p -U0` output by the diff's own structure. The scanner that checks this repository from outside keeps
// its own copy, as it must not run code from the repository it checks; a third user means one shared package.

/** git C-quotes a path with unusual bytes ("b/\346\270\254.txt"); returns the plain UTF-8 path. */
export const unquotePath = (raw) => {
  const s = raw.replace(/\t$/, '') // git ends a name holding a space with a tab, quoted or not
  if (!s.startsWith('"')) return s
  const bytes = []
  for (let i = 1; i < s.length - 1; i++) {
    if (s[i] !== '\\') {
      bytes.push(...Buffer.from(s[i]))
      continue
    }
    const n = s[++i]
    if (/[0-7]/.test(n)) {
      bytes.push(parseInt(s.slice(i, i + 3), 8))
      i += 2
    } else bytes.push({ a: 7, b: 8, t: 9, n: 10, v: 11, f: 12, r: 13 }[n] ?? n.charCodeAt(0))
  }
  return Buffer.from(bytes).toString('utf8')
}

const HUNK = /^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@/

/** Every added line, with the file it went into ('' when the file is deleted). `--- `/`+++ ` lines are a header only
 * between `diff --git` and the file's first hunk; inside a hunk, the counts of its `@@ -a,b +c,d @@` line say how many
 * lines are content, so an added "++ x" or removed "-- x" line is content whatever it starts with. A line inside a hunk
 * that is none of ' ', '+', '-', '\' throws, rather than letting the rest of the diff go unread. */
export function* addedLines(out) {
  let file = ''
  let header = false
  let old = 0
  let add = 0
  for (const l of out.split('\n')) {
    if (old > 0 || add > 0) {
      const c = l[0]
      if (c === '+' && add > 0) {
        add--
        yield { file, text: l.slice(1) }
      } else if (c === '-' && old > 0) old--
      else if (c === ' ' && old > 0 && add > 0) {
        old--
        add--
      } else if (c !== '\\')
        throw new Error(
          `diff-added: line outside the hunk's counts in ${file || '(no file)'}: ${JSON.stringify(l.slice(0, 80))}`,
        )
      continue
    }
    if (l.startsWith('diff --git ')) {
      header = true
      file = ''
      continue
    }
    const h = HUNK.exec(l)
    if (h) {
      header = false
      old = h[1] === undefined ? 1 : Number(h[1])
      add = h[2] === undefined ? 1 : Number(h[2])
    } else if (header && l.startsWith('+++ ')) {
      const p = unquotePath(l.slice(4))
      file = p.startsWith('b/') ? p.slice(2) : ''
    }
  }
  if (old > 0 || add > 0) throw new Error(`diff-added: diff ends inside a hunk of ${file || '(no file)'}`)
}
