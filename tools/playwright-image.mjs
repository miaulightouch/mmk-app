// The e2e job runs in Playwright's own image (.github/workflows/ci.yml), which holds the browsers and the system
// libraries they need for one Playwright version. That version has to be the one package-lock.json installs: an
// image of another version has other browser builds, and Playwright refuses to start them.
//   node tools/playwright-image.mjs        exits 1, saying what differs, when the two are not the same version
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const IMAGE = /mcr\.microsoft\.com\/playwright:v([^\s'"]+?)-noble\b/g

/** What is wrong (empty: nothing), from the texts of package-lock.json and the workflow. */
export function check(lockText, workflowText) {
  const pkg = JSON.parse(lockText).packages?.['node_modules/@playwright/test']
  if (!pkg?.version) return ['package-lock.json has no @playwright/test']
  const tags = [...workflowText.matchAll(IMAGE)].map((m) => m[1])
  if (tags.length === 0) return ['the workflow names no mcr.microsoft.com/playwright:v<version>-noble image']
  return tags
    .filter((tag) => tag !== pkg.version)
    .map((tag) => `the workflow's Playwright image is v${tag}, package-lock.json installs ${pkg.version}`)
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = resolve(import.meta.dirname, '..')
  const problems = check(
    readFileSync(resolve(root, 'package-lock.json'), 'utf8'),
    readFileSync(resolve(root, '.github/workflows/ci.yml'), 'utf8'),
  )
  for (const p of problems) console.error(p)
  if (problems.length) process.exit(1)
  console.log('the Playwright image matches package-lock.json')
}
