// Before any test: the dev server turns every module of the app into what the browser loads, once, so that the first
// test of each run finds the app as every later one does. Cold, the server makes a page's modules and the utility
// styles (UnoCSS reads each module as it is made) as the page asks, and a test that measures its layout then may find
// the style sheet short of the classes its page uses: the first project's (375) first look at a page got a layout
// with `order-*` missing, a chart canvas with no height. Files come in a few at a time, as a browser would.
import { readdirSync } from 'node:fs'
import { join, relative } from 'node:path'

const PORT = 5199
const SRC = new URL('../src/', import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1')

function modules(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name)
    if (e.isDirectory()) return e.name === '__tests__' || e.name === 'local' ? [] : modules(p)
    return /\.(vue|ts|css)$/.test(e.name) && !e.name.endsWith('.d.ts') ? [p] : []
  })
}

export default async function warmUp() {
  const base = `http://127.0.0.1:${PORT}`
  const urls = ['/', ...modules(SRC).map((p) => '/src/' + relative(SRC, p).replaceAll('\\', '/'))]
  const queue = [...urls]
  const failed: string[] = []
  await Promise.all(
    Array.from({ length: 8 }, async () => {
      for (let u = queue.shift(); u; u = queue.shift()) {
        const r = await fetch(base + u).catch(() => null)
        if (!r?.ok) failed.push(u)
        else await r.arrayBuffer()
      }
    }),
  )
  if (failed.length) throw new Error(`warm-up could not load: ${failed.slice(0, 5).join(' ')}`)
  // The utility styles, as made from all of it.
  const css = await fetch(base + '/@id/__x00__virtual:uno.css').catch(() => null)
  if (css) await css.arrayBuffer()
}
