// One sample that must hit and one that must not, for every rule of tools/shortcut-lint.mjs.
//   node --test tools/shortcut-lint.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { checkB6, checkE2eTexts, checkP3, fnBodyLines, lintFile, rustViews, testRanges } from './shortcut-lint.mjs'

const rules = (path, text) => lintFile(path, text).filter((h) => !h.waived).map((h) => `${h.rule}:${h.line}`)

test('A2: a Chinese or Japanese literal in code hits; a comment, a test module, a locale file and a waiver do not', () => {
  assert.deepEqual(rules('core/src/a.rs', 'fn f() -> &str {\n    "強擊"\n}\n'), ['A2:2'])
  assert.deepEqual(rules('src/lib/a.ts', "const n = '強擊'\n"), ['A2:1'])
  assert.deepEqual(rules('core/src/a.rs', '// 強擊 is a skill\n/// 強擊\n/* 強擊 */\nfn f() {}\n'), [])
  assert.deepEqual(rules('src/lib/a.ts', '// 強擊\n/* 強擊 */\nconst a = 1 // 強擊\n'), [])
  assert.deepEqual(rules('src/App.vue', '<template><!-- 強擊 --><p>{{ t(k) }}</p></template>\n'), [])
  // The tests module in the middle of a file ends where its braces end: code after it is checked again.
  const mid = 'fn a() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() { let _ = "強擊"; }\n}\nfn b() -> &\'static str {\n    "強擊"\n}\n'
  assert.deepEqual(rules('core/src/a.rs', mid), ['A2:8'])
  assert.deepEqual(rules('src/locales/zh-TW.ts', "export default { a: '強擊' }\n"), [])
  assert.deepEqual(rules('src/lib/__tests__/a.test.ts', "expect(x).toBe('強擊')\n"), [])
  assert.deepEqual(rules('src/lib/a.ts', "// shortcut-ok(A2): the language's own name\nconst n = '日本語'\n"), [])
  // A waiver without a reason does not count.
  assert.deepEqual(rules('src/lib/a.ts', "// shortcut-ok(A2):\nconst n = '日本語'\n"), ['A2:2'])
})

test('C10 and C13: ignored, skipped, focused tests and local paths in tests', () => {
  assert.deepEqual(rules('core/src/a.rs', '#[test]\n#[ignore]\nfn t() {}\n'), ['C10:2', 'C13:2'])
  assert.deepEqual(rules('core/src/a.rs', '#[test]\nfn t() {}\n'), [])
  assert.deepEqual(rules('src/lib/__tests__/a.test.ts', "test.skip('x', () => {})\n"), ['C13:1'])
  assert.deepEqual(rules('e2e/a.spec.ts', "test.only('x', () => {})\ntest.fixme('y')\n"), ['C13:1', 'C13:2'])
  assert.deepEqual(rules('e2e/a.spec.ts', "test('x', () => {})\n"), [])
  assert.deepEqual(rules('core/src/a.rs', '#[cfg(test)]\nmod t {\n    const P: &str = "/mnt/data/x";\n}\n'), ['C10:3'])
  assert.deepEqual(rules('core/src/a.rs', 'const P: &str = "/mnt/data/x";\n'), [])
  assert.deepEqual(rules('src/lib/__tests__/a.test.ts', "const p = 'D:\\\\build\\\\x'\n"), ['C10:1'])
})

test('E19: a thrown-away write, and a failed read treated as empty', () => {
  assert.deepEqual(rules('src-tauri/src/a.rs', 'fn f() {\n    let _ = std::fs::write(p, b);\n}\n'), ['E19:2'])
  assert.deepEqual(rules('src-tauri/src/a.rs', 'fn f() {\n    let _ = fs::remove_file(p);\n}\n'), ['E19:2'])
  assert.deepEqual(rules('src-tauri/src/a.rs', 'fn f() -> Result<(), E> {\n    fs::write(p, b)?;\n    Ok(())\n}\n'), [])
  assert.deepEqual(rules('src-tauri/src/a.rs', 'fn f() -> Config {\n    std::fs::read_to_string(p)\n        .ok()\n        .and_then(|s| serde_json::from_str(&s).ok())\n        .unwrap_or_default()\n}\n'), ['E19:2'])
  assert.deepEqual(rules('src-tauri/src/a.rs', 'fn f() -> Config {\n    let x = other();\n    x.unwrap_or_default()\n}\n'), [])
  assert.deepEqual(rules('src-tauri/src/a.rs', '#[cfg(test)]\nmod t {\n    fn f() { let _ = std::fs::write(p, b); }\n}\n'), [])
  assert.deepEqual(rules('src-tauri/src/a.rs', 'fn f() {\n    // shortcut-ok(E19): the file is only a cache\n    let _ = std::fs::remove_file(p);\n}\n'), [])
})

test('E22: a static with state inside a function, not at the top of a file or a module', () => {
  assert.deepEqual(rules('src-tauri/src/a.rs', 'fn f() {\n    static N: AtomicU64 = AtomicU64::new(0);\n}\n'), ['E22:2'])
  assert.deepEqual(rules('src-tauri/src/a.rs', 'fn f() -> &\'static P {\n    static PATH: OnceLock<P> = OnceLock::new();\n    PATH.get_or_init(p)\n}\n'), ['E22:2'])
  assert.deepEqual(rules('src-tauri/src/a.rs', 'static N: AtomicU64 = AtomicU64::new(0);\nmod m {\n    static M: Mutex<u8> = Mutex::new(0);\n}\nfn f() {}\n'), [])
  assert.deepEqual(rules('src-tauri/src/a.rs', 'fn f() {\n    static NAME: &str = "x";\n}\n'), [])
})

test('F24: serde(default) in code that is not a test', () => {
  assert.deepEqual(rules('src-tauri/src/a.rs', '#[derive(Deserialize)]\n#[serde(default)]\nstruct C {}\n'), ['F24:2'])
  assert.deepEqual(rules('src-tauri/src/a.rs', '#[serde(rename_all = "camelCase", default)]\nstruct C {}\n'), ['F24:1'])
  assert.deepEqual(rules('src-tauri/src/a.rs', '#[serde(rename_all = "camelCase")]\nstruct C {}\n'), [])
  assert.deepEqual(rules('src-tauri/src/a.rs', '#[cfg(test)]\nmod t {\n    #[serde(default)]\n    struct C {}\n}\n'), [])
})

test('B6: a new offset constant needs a drift counter in the same change', () => {
  const add = (file, ...lines) => `+++ b/${file}\n@@ -1,0 +1,${lines.length} @@\n${lines.map((l) => '+' + l).join('\n')}\n`
  assert.equal(checkB6(add('core/src/msg.rs', 'const NAME_AT: usize = 12;')).length, 1)
  assert.equal(checkB6(add('core/src/msg.rs', 'const NAME_AT: usize = 12;', 'self.drift.miss(KIND);')).length, 0)
  assert.equal(checkB6(add('core/src/other.rs', 'const NAME_AT: usize = 12;')).length, 0)
  assert.equal(checkB6(add('core/src/msg.rs', 'const LIMIT: usize = 12;')).length, 0)
})

test('P3: the PR text needs a Verification section', () => {
  assert.equal(checkP3('## Verification\n- cargo test').length, 0)
  assert.equal(checkP3('## Summary\nstuff').length, 1)
  assert.equal(checkP3('').length, 1)
  assert.equal(checkP3(undefined).length, 1)
})

test('the scanner: strings, raw strings and lifetimes do not confuse the braces', () => {
  const src = 'fn a<\'x>(s: &\'x str) {\n    let t = "} {";\n    let r = r#"}"#;\n    let c = \'}\';\n}\n#[cfg(test)]\nmod t {\n    fn b() {}\n}\nfn c() {}\n'
  const { shape } = rustViews(src)
  assert.deepEqual(testRanges(shape), [[6, 9]])
  assert.ok(fnBodyLines(shape).has(2))
  assert.ok(!fnBodyLines(shape).has(10))
})

test('exit codes: 0 in warning mode, 1 for a hit with --strict, 2 when the script itself fails', () => {
  const dir = mkdtempSync(join(tmpdir(), 'shortcut-lint-'))
  try {
    writeFileSync(join(dir, 'a.ts'), "const n = '強擊'\n")
    const run = (...args) => spawnSync(process.execPath, [fileURLToPath(new URL('./shortcut-lint.mjs', import.meta.url)), dir, ...args], { encoding: 'utf8' })
    assert.equal(run().status, 0)
    assert.equal(run('--strict').status, 1)
    // Not a git repository: the diff for --pr cannot be read.
    const failed = run('--pr', 'origin/main')
    assert.equal(failed.status, 2)
    assert.match(failed.stderr, /shortcut-lint: failed/)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('A2 in e2e: a literal that is part of a UI text hits; a name from the test data, a comment and a waiver do not', () => {
  const texts = ['已重置，進度要等這個角色上線後才會更新。', 'NPC 商店商品']
  const hits = (path, text) => checkE2eTexts(path, text, texts).filter((h) => !h.waived).map((h) => h.line)
  assert.deepEqual(hits('e2e/a.spec.ts', "await expect(x.getByText('已重置')).toHaveCount(1)\n"), [1])
  assert.deepEqual(hits('e2e/a.spec.ts', "L('common.countOf', { name: 'NPC 商店商品', n: 2 })\n"), [1])
  // Test data, a comment, one character, a waiver; and not an e2e file.
  assert.deepEqual(hits('e2e/a.spec.ts', "await expect(x).toHaveText('角色甲')\n// 已重置\nfill('米')\n"), [])
  assert.deepEqual(hits('e2e/a.spec.ts', "// shortcut-ok(A2): test data\nfill('已重置')\n"), [])
  assert.deepEqual(hits('src/lib/a.ts', "const s = '已重置'\n"), [])
  // No locale files (another repository): nothing to compare with.
  assert.deepEqual(checkE2eTexts('e2e/a.spec.ts', "getByText('已重置')\n", []), [])
})

test('A2 in e2e: a UI text with its values filled in hits, written out or as a template literal', () => {
  const texts = ['另有 {n} 次破防未標出', 'ほか {n} 回のブレイクは未表示', '{name} 共 {n|次|次}']
  const hits = (text) => checkE2eTexts('e2e/a.spec.ts', text, texts).filter((h) => !h.waived).map((h) => h.line)
  assert.deepEqual(hits("getByText('另有 3 次破防未標出')\n"), [1])
  assert.deepEqual(hits("getByText('ほか 3 回のブレイクは未表示')\n"), [1])
  assert.deepEqual(hits("getByText(`另有 ${n} 次破防`)\n"), [1])
  assert.deepEqual(hits("getByText('3 次破防未標出')\n"), [1])
  // Pieces of two different texts are not one text; one character of a text is not a hit; test data is not.
  assert.deepEqual(hits("getByText(`另有 ${n} 回のブレイク`)\n"), [])
  assert.deepEqual(hits("getByText('角色甲 共 3 次')\n"), [])
  assert.deepEqual(hits("getByText('另有一位玩家')\n"), [])
})
