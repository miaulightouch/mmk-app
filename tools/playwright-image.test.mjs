import { test } from 'node:test'
import assert from 'node:assert/strict'
import { check } from './playwright-image.mjs'

const lock = (version) => JSON.stringify({ packages: { 'node_modules/@playwright/test': { version } } })
const workflow = (tag) => `    container:\n      image: mcr.microsoft.com/playwright:v${tag}-noble\n`

test('the same version passes', () => {
  assert.deepEqual(check(lock('1.65.2'), workflow('1.65.2')), [])
})

test('another version is named', () => {
  assert.deepEqual(check(lock('1.66.0'), workflow('1.65.2')), [
    "the workflow's Playwright image is v1.65.2, package-lock.json installs 1.66.0",
  ])
})

test('a workflow without the image is refused', () => {
  assert.equal(check(lock('1.65.2'), 'runs-on: ubuntu-latest\n').length, 1)
})

test('a lock file without Playwright is refused', () => {
  assert.deepEqual(check(JSON.stringify({ packages: {} }), workflow('1.65.2')), [
    'package-lock.json has no @playwright/test',
  ])
})
