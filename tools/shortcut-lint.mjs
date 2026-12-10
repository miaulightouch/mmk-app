// Checks the rules of the project's "no shortcut" standard that a machine can check. Run on a repository root:
//   node tools/shortcut-lint.mjs [root]                 report every hit, exit 0 (warning mode)
//   node tools/shortcut-lint.mjs [root] --strict        exit 1 when there is a hit
//   Exit 2 when the script itself fails (a bad argument, git or a file it cannot read): never taken for "no hits" or
//   for "hits" (a CI step checks for it apart from the hits it prints).
//   node tools/shortcut-lint.mjs [root] --pr <base> --pr-body <file>
//                                                       also the checks of a change: B6 (against the diff from <base>), P3 (the PR text)
// Each hit prints `<rule> <path>:<line> <text>`. A hit is waived by a comment on its line or the line above:
//   shortcut-ok(<rule>): <reason>        (the reason is required; waivers are counted in the summary)
// Rules, as numbered in the standard:
//   A2   a Chinese or Japanese literal in code that is not a comment (a UI text is a locale key; a game term comes from the client's tables)
//   C10  a test that is ignored, or that names a path of this machine
//   C13  a test skipped, disabled or focused (skip, fixme, only, #[ignore])
//   E19  an error from writing a file thrown away (`let _ = fs::write…`), or a failed read treated as empty (`unwrap_or_default` just after a read)
//   E22  a static with interior state inside a function body
//   F24  serde(default) in non-test Rust (before release nothing reads an old file)
//   B6   a new offset or opcode constant in the parsers without a drift counter in the same change
//   P3   the PR text has no Verification section
//   A2   (e2e) a Chinese or Japanese literal in a test that is part of a UI text (src/locales): find it by its key (e2e/text.ts)
// Not covered here (not mechanical): D18 is `cargo check` (dead_code) and `vue-tsc --noUnusedLocals`, run by the CI.
import { execFileSync } from 'node:child_process'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join, relative, sep } from 'node:path'

const CJK = /[぀-ヿ㐀-䶿一-鿿豈-﫿ｦ-ﾟ]/
const WAIVER = /shortcut-ok\(([A-Z]\d+)\):\s*\S/

/** Where each kind of file is checked for A2: product code only. */
const A2_SKIP = [
  /(^|\/)(locales|dev|__tests__|e2e|fixtures|tools|ops|docs|extensions|cli|tests|benches|node_modules|target|dist)\//,
  /(^|\/)src\/types\.ts$/,
  /\.(test|spec)\.[tj]s$/,
  /(^|\/)build\.rs$/,
]

export const isRust = (p) => p.endsWith('.rs')
export const isFront = (p) => /\.(ts|vue|mjs|js)$/.test(p)

/** Rust source with comments cut out (replaced by spaces, line numbers kept), and the same with string contents cut out
 * too (`shape`: only the braces and keywords are left, to tell where a function or a test module begins and ends). */
export function rustViews(text) {
  let code = ''
  let shape = ''
  let i = 0
  const n = text.length
  const put = (c, s) => {
    code += c
    shape += s
  }
  while (i < n) {
    const c = text[i]
    const d = text[i + 1]
    if (c === '/' && d === '/') {
      while (i < n && text[i] !== '\n') {
        put(' ', ' ')
        i++
      }
    } else if (c === '/' && d === '*') {
      let depth = 0
      do {
        if (text[i] === '/' && text[i + 1] === '*') {
          depth++
          put('  ', '  ')
          i += 2
        } else if (text[i] === '*' && text[i + 1] === '/') {
          depth--
          put('  ', '  ')
          i += 2
        } else {
          put(text[i] === '\n' ? '\n' : ' ', text[i] === '\n' ? '\n' : ' ')
          i++
        }
      } while (depth > 0 && i < n)
    } else if (c === 'r' && /^r#*"/.test(text.slice(i, i + 40)) && !/[A-Za-z0-9_]/.test(text[i - 1] ?? ' ')) {
      const hashes = /^r(#*)"/.exec(text.slice(i, i + 40))[1]
      const end = text.indexOf('"' + hashes, i + 2 + hashes.length)
      const stop = end < 0 ? n : end + 1 + hashes.length
      for (; i < stop; i++) put(text[i], text[i] === '\n' ? '\n' : ' ')
    } else if (c === '"') {
      put(c, ' ')
      i++
      while (i < n && text[i] !== '"') {
        if (text[i] === '\\') {
          put(text[i], ' ')
          i++
        }
        put(text[i], text[i] === '\n' ? '\n' : ' ')
        i++
      }
      if (i < n) {
        put('"', ' ')
        i++
      }
    } else if (c === "'") {
      // A character literal ('x', '\n', '\u{..}') or a lifetime ('a).
      const m = /^'(\\u\{[0-9a-fA-F]+\}|\\.|[^\\'])'/.exec(text.slice(i, i + 12))
      if (m) {
        put(m[0], ' '.repeat(m[0].length))
        i += m[0].length
      } else {
        put(c, c)
        i++
      }
    } else {
      put(c, c)
      i++
    }
  }
  return { code, shape }
}

/** The line ranges (1-based, inclusive) of `#[cfg(test)]` items, by their braces. */
export function testRanges(shape) {
  const ranges = []
  const re = /#\[cfg\(test\)\]/g
  let m
  while ((m = re.exec(shape))) {
    const open = shape.indexOf('{', m.index)
    const semi = shape.indexOf(';', m.index)
    if (open < 0 || (semi >= 0 && semi < open)) continue
    let depth = 0
    let j = open
    for (; j < shape.length; j++) {
      if (shape[j] === '{') depth++
      else if (shape[j] === '}' && --depth === 0) break
    }
    const line = (k) => shape.slice(0, k).split('\n').length
    ranges.push([line(m.index), line(j)])
    re.lastIndex = j
  }
  return ranges
}

/** The lines (1-based) that are inside a function body, by braces. */
export function fnBodyLines(shape) {
  const lines = new Set()
  const stack = []
  let line = 1
  let head = '' // what came since the last `;`, `{` or `}`
  for (const c of shape) {
    if (c === '\n') {
      line++
      if (stack.includes(true)) lines.add(line)
      head += ' '
      continue
    }
    if (c === '{') {
      stack.push(/\bfn\s+\w+/.test(head) || /\bfn\s*\(/.test(head))
      head = ''
    } else if (c === '}') {
      stack.pop()
      head = ''
    } else if (c === ';') head = ''
    else head += c
  }
  return lines
}

/** Comments of a TypeScript, JavaScript or Vue file cut out (line numbers kept). A `//` counts only where it follows a space
 * or begins a line (a URL's does not). */
export function frontCode(text) {
  const blank = (s) => s.replace(/[^\n]/g, ' ')
  return text
    .replace(/<!--[\s\S]*?-->/g, blank)
    .replace(/\/\*[\s\S]*?\*\//g, blank)
    .replace(/(^|[\s;,{(])\/\/[^\n]*/gm, (m, p) => p + ' '.repeat(m.length - p.length))
}

const WRITES = /\b(?:fs::)?(write_atomic|write|rename|remove_file|remove_dir_all|remove_dir|create_dir_all|create_dir|copy|set_permissions)\s*\(/
const READS = /\b(?:fs::)?(read_to_string|read|from_slice|from_str)\s*[(:]/

/**
 * All hits of a file's own rules.
 * @param {string} path forward-slash path from the repository root
 * @returns {{rule:string,line:number,text:string,waived:boolean}[]}
 */
export function lintFile(path, text) {
  const lines = text.split('\n')
  const hits = []
  const add = (rule, line, waivable = true) => {
    const waived = waivable && [lines[line - 1], lines[line - 2]].some((l) => l && WAIVER.exec(l)?.[1] === rule)
    hits.push({ rule, line, text: (lines[line - 1] ?? '').trim().slice(0, 140), waived })
  }
  const testFile = /(^|\/)(__tests__|e2e|tests)\//.test(path) || /\.(test|spec)\.[tj]s$/.test(path)

  if (isRust(path)) {
    const { code, shape } = rustViews(text)
    const clines = code.split('\n')
    const ranges = testRanges(shape)
    const inTest = (l) => testFile || ranges.some(([a, b]) => l >= a && l <= b)
    const skipA2 = A2_SKIP.some((re) => re.test(path))
    const inFn = fnBodyLines(shape)
    let lastReadHit = -10
    clines.forEach((cl, k) => {
      const l = k + 1
      if (!skipA2 && !inTest(l) && CJK.test(cl)) add('A2', l)
      if (/#\[ignore\b/.test(cl)) {
        add('C10', l)
        add('C13', l)
      }
      if (inTest(l) && (/\b[A-Za-z]:\\\\/.test(lines[k]) || /"\/(home|mnt)\//.test(lines[k]))) add('C10', l)
      if (!inTest(l)) {
        if (/\blet\s+_\s*=\s*[^;]*?/.test(cl) && WRITES.test(cl.slice(cl.indexOf('=')))) add('E19', l)
        if (/serde\(\s*(default|[^)]*,\s*default)\b/.test(cl)) add('F24', l)
        if (/\bstatic\s+[A-Z_0-9]+\s*:[^=]*\b(Mutex|RwLock|Atomic\w+|OnceLock|OnceCell|LazyLock)\b/.test(cl) && inFn.has(l)) add('E22', l)
      }
      if (!inTest(l) && READS.test(cl) && l > lastReadHit + 4) {
        const next = clines.slice(k, k + 5).join(' ')
        if (/\.unwrap_or_default\(\)/.test(next) || /\.unwrap_or\(\s*(Vec::new|String::new|Default::default)\(\)/.test(next)) {
          add('E19', l)
          lastReadHit = l
        }
      }
    })
  } else if (isFront(path)) {
    const code = frontCode(text).split('\n')
    const skipA2 = A2_SKIP.some((re) => re.test(path))
    code.forEach((cl, k) => {
      const l = k + 1
      if (!skipA2 && CJK.test(cl)) add('A2', l)
      if (/\b(test|it|describe)\s*\.\s*(skip|fixme|only)\b|\b(xit|xdescribe|fit|fdescribe)\s*\(|\.only\s*\(/.test(cl)) add('C13', l)
      if (testFile && (/['"`][A-Za-z]:\\\\/.test(lines[k]) || /['"`]\/(home|mnt)\//.test(lines[k]))) add('C10', l)
    })
  }
  return hits
}

/** B6: from a diff (`git diff -U0`), the files where an offset or opcode constant was added without a drift counter. */
export function checkB6(diffText) {
  const hits = []
  let file = ''
  let line = 0
  const added = new Map()
  for (const l of diffText.split('\n')) {
    if (l.startsWith('+++ b/')) file = l.slice(6)
    else if (l.startsWith('@@')) line = Number(/\+(\d+)/.exec(l)?.[1] ?? 0) - 1
    else if (l.startsWith('+') && !l.startsWith('+++')) {
      line++
      const a = added.get(file) ?? { consts: [], drift: false }
      if (/^\+\s*(pub(\([a-z]+\))?\s+)?const\s+[A-Z0-9_]*(_FROM_END|_AT|_OFFSET|_OFF|_OPCODE)\b/.test(l)) a.consts.push([line, l.slice(1).trim()])
      if (/drift/i.test(l)) a.drift = true
      added.set(file, a)
    }
  }
  for (const [f, a] of added) {
    if (!/(^|\/)(msg|records|gamedata|character|inventory|arbeit|missions|altering)\.rs$/.test(f)) continue
    if (a.drift) continue
    for (const [line, text] of a.consts) hits.push({ rule: 'B6', path: f, line, text: text.slice(0, 140), waived: false })
  }
  return hits
}

/** P3: the PR text must have a Verification section. */
export function checkP3(body) {
  return /^#{1,6}\s*Verification\b/im.test(body ?? '') ? [] : [{ rule: 'P3', path: '(PR text)', line: 0, text: 'no "Verification" section', waived: false }]
}

function* walk(dir, root) {
  for (const name of readdirSync(dir)) {
    // Not a dot directory either (.git, .github, a checkout of this script's own repository for another's CI).
    if (name.startsWith('.') || name === 'node_modules' || name === 'target' || name === 'dist') continue
    const p = join(dir, name)
    const st = statSync(p)
    if (st.isDirectory()) yield* walk(p, root)
    else yield relative(root, p).split(sep).join('/')
  }
}

/** The UI's texts in the languages written in Chinese or Japanese (src/locales), as the e2e check reads them: the
 * quoted value of each `'key': '…'` line. None where the repository has no locale files. */
export function localeTexts(root) {
  const out = []
  for (const f of ['zh-TW.ts', 'ja.ts']) {
    let text
    try {
      text = readFileSync(join(root, 'src', 'locales', f), 'utf8')
    } catch (e) {
      if (e.code === 'ENOENT') continue
      throw e
    }
    for (const m of text.matchAll(/^\s*'[^']+':\s*(['"`])(.*)\1,?\s*$/gm)) out.push(m[2])
  }
  return out
}

/** A UI text cut at its `{name}`s (`{n|one|other}` too): the pieces written out. */
export const textPieces = (t) => t.split(/\{\w+(?:\|[^}]*)?\}/)

/** A literal cut where a test fills in a value (`${…}`, a number): its pieces that have Chinese or Japanese. */
export const literalPieces = (lit) => lit.split(/\$\{[^}]*\}|[0-9]+(?:[.,][0-9]+)*/).filter((p) => CJK.test(p))

/** Whether `lit` is part of one of the texts (`pieces`: each text's textPieces), values filled in or not. */
export function partOfText(lit, pieces) {
  const want = literalPieces(lit)
  if (!want.length || want.join('').replace(/[^぀-ヿ㐀-䶿一-鿿豈-﫿ｦ-ﾟ]/g, '').length < 2) return false
  return pieces.some((ps) => want.every((w) => ps.some((p) => p.includes(w))))
}

/**
 * A2 in an e2e test: a string literal with Chinese or Japanese in it that is part of one of the UI's texts. Found by
 * its text, a test breaks when the text is reworded, and passes on a text in another language that only looks
 * alike; e2e/text.ts gives the text of a key. Names from the test data (made up, not UI texts) are not hits.
 * A text's `{name}`s and a literal's `${…}` and numbers stand for whatever is filled in: the literal is cut there,
 * and it is a hit when each piece with Chinese or Japanese in it is part of one piece of the same text (so
 * `另有 3 次破防` and `另有 ${n} 次破防` are parts of `另有 {n} 次破防未標出`).
 */
export function checkE2eTexts(path, text, texts) {
  if (!/(^|\/)e2e\//.test(path) || !isFront(path) || !texts.length) return []
  const lines = text.split('\n')
  const hits = []
  const pieces = texts.map(textPieces)
  frontCode(text)
    .split('\n')
    .forEach((cl, k) => {
      for (const m of cl.matchAll(/(['"`])((?:\\.|(?!\1).)*)\1/g)) {
        const lit = m[2]
        if (lit.length < 2 || !CJK.test(lit) || !partOfText(lit, pieces)) continue
        const waived = [lines[k], lines[k - 1]].some((l) => l && WAIVER.exec(l)?.[1] === 'A2')
        hits.push({ rule: 'A2', path, line: k + 1, text: lines[k].trim().slice(0, 140), waived })
        break
      }
    })
  return hits
}

export function lintTree(root) {
  const out = []
  const texts = localeTexts(root)
  for (const path of walk(root, root)) {
    if (!isRust(path) && !isFront(path)) continue
    const text = readFileSync(join(root, path), 'utf8')
    for (const h of lintFile(path, text)) out.push({ ...h, path })
    out.push(...checkE2eTexts(path, text, texts))
  }
  return out
}

export function report(hits, strict) {
  const live = hits.filter((h) => !h.waived)
  for (const h of live) console.log(`${h.rule} ${h.path}:${h.line} ${h.text}`)
  const byRule = {}
  for (const h of live) byRule[h.rule] = (byRule[h.rule] ?? 0) + 1
  const waived = hits.length - live.length
  console.log(
    `shortcut-lint: ${live.length} hit(s)${Object.keys(byRule).length ? ' (' + Object.entries(byRule).map(([r, n]) => `${r}: ${n}`).join(', ') + ')' : ''}, ${waived} waived${strict ? '' : ' [warning mode]'}`,
  )
  return strict && live.length > 0 ? 1 : 0
}

if (import.meta.url === `file://${process.argv[1]}` || process.argv[1]?.endsWith('shortcut-lint.mjs')) {
  const args = process.argv.slice(2)
  const flag = (f) => {
    const i = args.indexOf(f)
    return i < 0 ? undefined : args[i + 1]
  }
  let code
  try {
    const root = args.find((a, i) => !a.startsWith('--') && !['--pr', '--pr-body'].includes(args[i - 1])) ?? '.'
    const hits = lintTree(root)
    const base = flag('--pr')
    if (base) {
      const diff = execFileSync('git', ['-C', root, 'diff', '-U0', `${base}...HEAD`], { encoding: 'utf8', maxBuffer: 1 << 28 })
      hits.push(...checkB6(diff))
    }
    const bodyFile = flag('--pr-body')
    if (bodyFile !== undefined) hits.push(...checkP3(readFileSync(bodyFile, 'utf8')))
    code = report(hits, args.includes('--strict'))
  } catch (e) {
    console.error(`shortcut-lint: failed: ${e?.stack ?? e}`)
    code = 2
  }
  process.exit(code)
}
