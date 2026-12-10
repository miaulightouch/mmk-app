import { test } from 'node:test'
import assert from 'node:assert/strict'
import { check, images } from './playwright-image.mjs'

const DIGEST = 'sha256:' + 'ab'.repeat(32)
const lock = (version) => JSON.stringify({ packages: { 'node_modules/@playwright/test': { version } } })
const workflow = (tag, digest = DIGEST) =>
  `    container:\n      image: mcr.microsoft.com/playwright:v${tag}-noble${digest ? `@${digest}` : ''}\n`

test('the same version, pinned, passes', () => {
  assert.deepEqual(check(lock('1.65.2'), workflow('1.65.2')), [])
  assert.deepEqual(images(workflow('1.65.2')), [{ tag: 'v1.65.2-noble', version: '1.65.2', digest: DIGEST }])
})

test('another version is named', () => {
  assert.deepEqual(check(lock('1.66.0'), workflow('1.65.2')), [
    "the workflow's Playwright image is v1.65.2, package-lock.json installs 1.66.0",
  ])
})

test('an image without a digest is refused', () => {
  assert.deepEqual(check(lock('1.65.2'), workflow('1.65.2', '')), [
    "the workflow's Playwright image v1.65.2-noble has no @sha256: digest",
  ])
})

test('a digest that is not a whole sha256 is not taken for one', () => {
  assert.equal(check(lock('1.65.2'), workflow('1.65.2', 'sha256:abc')).length, 1)
})

test('a workflow without the image is refused', () => {
  assert.equal(check(lock('1.65.2'), 'runs-on: ubuntu-latest\n').length, 1)
})

test('a lock file without Playwright is refused', () => {
  assert.deepEqual(check(JSON.stringify({ packages: {} }), workflow('1.65.2')), [
    'package-lock.json has no @playwright/test',
  ])
})
