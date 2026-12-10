// node --test tools/diff-added.test.mjs
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { addedLines } from './diff-added.mjs'

const all = (s) => [...addedLines(s)]

test('a removed "-- x" and an added "++ y" are content, not a header', () => {
  const d = [
    'commit 1',
    '',
    'diff --git a/f b/f',
    'index 1..2 100644',
    '--- a/f',
    '+++ b/f',
    '@@ -1 +1,2 @@',
    '--- old',
    '+++ new',
    '+next',
    '',
  ].join('\n')
  assert.deepEqual(all(d), [
    { file: 'f', text: '++ new' },
    { file: 'f', text: 'next' },
  ])
})
test('counts: omitted count is 1, a 0 side has no lines, several hunks and files', () => {
  const d = [
    'diff --git a/a b/a',
    '--- a/a',
    '+++ b/a',
    '@@ -3,0 +4 @@',
    '+x',
    '@@ -9,2 +9,0 @@',
    '-y',
    '-z',
    'diff --git a/b b/b',
    'new file mode 100644',
    '--- /dev/null',
    '+++ "b/\\346\\227\\245.txt"',
    '@@ -0,0 +1,2 @@',
    '+p',
    '+q',
    '\\ No newline at end of file',
  ].join('\n')
  assert.deepEqual(all(d), [
    { file: 'a', text: 'x' },
    { file: '日.txt', text: 'p' },
    { file: '日.txt', text: 'q' },
  ])
})
test('a deleted file yields no added lines and an empty name', () => {
  const d = [
    'diff --git a/g b/g',
    'deleted file mode 100644',
    '--- a/g',
    '+++ /dev/null',
    '@@ -1 +0,0 @@',
    '-gone',
  ].join('\n')
  assert.deepEqual(all(d), [])
})
test('a line the counts do not allow, or a diff cut inside a hunk, throws', () => {
  assert.throws(
    () => all(['diff --git a/f b/f', '--- a/f', '+++ b/f', '@@ -1 +1 @@', '+a', '+b'].join('\n')),
    /outside the hunk/,
  )
  assert.throws(
    () => all(['diff --git a/f b/f', '--- a/f', '+++ b/f', '@@ -1,2 +1 @@', '-a'].join('\n')),
    /ends inside a hunk/,
  )
})
