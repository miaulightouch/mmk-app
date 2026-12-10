// The e2e job runs in Playwright's own image (.github/workflows/ci.yml), which holds the browsers and the system
// libraries they need for one Playwright version. That version has to be the one package-lock.json installs: an
// image of another version has other browser builds, and Playwright refuses to start them. The image is named by its
// tag and pinned by its digest (`tag@sha256:…`): the digest is what is pulled, so the job does not change when the tag
// is pushed again; the tag says which version it is.
//   node tools/playwright-image.mjs              exits 1, saying what differs, when the image is not the version
//                                                package-lock.json installs, or has no digest
//   node tools/playwright-image.mjs --registry   also asks the registry what the tag points at, and warns (a GitHub
//                                                annotation) when that is not the pinned digest: the tag was pushed
//                                                again. Only a warning: the pinned image is still the one pulled, and a
//                                                push upstream should not fail every pull request until it is pinned anew
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const IMAGE = /mcr\.microsoft\.com\/playwright:v([^\s'"@]+?)-noble(?:@(sha256:[0-9a-f]{64}))?(?=[\s'"]|$)/gm

/** The workflow's Playwright images: [{ tag, version, digest }]. */
export function images(workflowText) {
  return [...workflowText.matchAll(IMAGE)].map((m) => ({ tag: `v${m[1]}-noble`, version: m[1], digest: m[2] }))
}

/** What is wrong (empty: nothing), from the texts of package-lock.json and the workflow. */
export function check(lockText, workflowText) {
  const pkg = JSON.parse(lockText).packages?.['node_modules/@playwright/test']
  if (!pkg?.version) return ['package-lock.json has no @playwright/test']
  const found = images(workflowText)
  if (found.length === 0) return ['the workflow names no mcr.microsoft.com/playwright:v<version>-noble image']
  return found.flatMap(({ tag, version, digest }) => [
    ...(version === pkg.version
      ? []
      : [`the workflow's Playwright image is v${version}, package-lock.json installs ${pkg.version}`]),
    ...(digest ? [] : [`the workflow's Playwright image ${tag} has no @sha256: digest`]),
  ])
}

/** The digest the registry gives for `tag` (an image index: the one digest for every platform). */
export async function registryDigest(tag) {
  const res = await fetch(`https://mcr.microsoft.com/v2/playwright/manifests/${tag}`, {
    method: 'HEAD',
    headers: {
      accept: 'application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json',
    },
  })
  if (!res.ok) throw new Error(`${tag}: the registry answered ${res.status}`)
  const digest = res.headers.get('docker-content-digest')
  if (!digest) throw new Error(`${tag}: the registry gave no digest`)
  return digest
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = resolve(import.meta.dirname, '..')
  const workflow = readFileSync(resolve(root, '.github/workflows/ci.yml'), 'utf8')
  const problems = check(readFileSync(resolve(root, 'package-lock.json'), 'utf8'), workflow)
  if (!problems.length && process.argv.includes('--registry')) {
    for (const { tag, digest } of images(workflow)) {
      const now = await registryDigest(tag)
      if (now !== digest) console.log(`::warning::${tag} now points at ${now}; the workflow pins ${digest}`)
    }
  }
  for (const p of problems) console.error(p)
  if (problems.length) process.exit(1)
  console.log('the Playwright image matches package-lock.json and is pinned by its digest')
}
