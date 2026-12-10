// Which e2e specs a change can affect, from the app's real module graph (Vite's build of it), not a list of paths
// kept by hand: a spec is affected when a changed file is among the modules its pages are built from.
// Playwright's own --only-changed follows only what a test file imports, not the app code its page loads.
//   node tools/affected-e2e.mjs <base ref>        prints `all`, or the affected spec files one a line (none: nothing)
import { execFileSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { relative, resolve } from 'node:path'
import { build } from 'vite'

const root = resolve(import.meta.dirname, '..')
const base = process.argv[2]
if (!base) {
  console.error('usage: node tools/affected-e2e.mjs <base ref>')
  process.exit(1)
}

/** What each spec opens: the pages it renders. Every spec also renders the app's frame (main.ts and what it
 * imports up front). A new spec goes here; one missing is an error. */
const SPECS = {
  'e2e/meter.spec.ts': ['src/views/MeterPage.vue'],
  'e2e/live.spec.ts': ['src/views/MeterPage.vue'],
  'e2e/profile.spec.ts': ['src/views/MeterPage.vue'],
  'e2e/analysis.spec.ts': ['src/views/MeterPage.vue', 'src/views/AnalysisPage.vue'],
  'e2e/hit-receipt-gaps.spec.ts': ['src/views/MeterPage.vue', 'src/views/AnalysisPage.vue'],
  'e2e/i18n.spec.ts': ['src/views/MeterPage.vue', 'src/views/ViewerSettingsPage.vue'],
  'e2e/personal-only.spec.ts': ['src/views/MeterPage.vue', 'src/views/AnalysisPage.vue'],
  'e2e/progress.spec.ts': ['src/views/MeterPage.vue', 'src/views/ProgressPage.vue'],
  'e2e/quests.spec.ts': ['src/views/MeterPage.vue', 'src/views/QuestsPage.vue'],
  'e2e/shops.spec.ts': ['src/views/MeterPage.vue', 'src/views/BarterPage.vue'],
  'e2e/altering.spec.ts': ['src/views/MeterPage.vue', 'src/views/AlteringPage.vue'],
  'e2e/guild-chat.spec.ts': ['src/views/MeterPage.vue', 'src/views/GuildChatPage.vue'],
  'e2e/overlay.spec.ts': ['src/overlay/OverlayApp.vue'],
  'e2e/minimap.spec.ts': ['src/overlay/MinimapApp.vue'],
  'e2e/meter-overlay.spec.ts': ['src/overlay/MeterApp.vue'],
  'e2e/altering-overlay.spec.ts': ['src/overlay/AlteringApp.vue'],
  'e2e/page-meta.spec.ts': [
    'src/views/MeterPage.vue',
    'src/views/ProgressPage.vue',
    'src/views/AlteringPage.vue',
    'src/views/GuildChatPage.vue',
  ],
  'e2e/tab-swipe.spec.ts': [
    'src/views/MeterPage.vue',
    'src/views/ProgressPage.vue',
    'src/views/AnalysisPage.vue',
    'src/views/SettingsPage.vue',
    'src/views/ViewerSettingsPage.vue',
  ],
  'e2e/character.spec.ts': ['src/views/MeterPage.vue', 'src/views/CharacterPage.vue'],
  'e2e/items.spec.ts': ['src/views/MeterPage.vue', 'src/views/ItemsPage.vue'],
  'e2e/settings.spec.ts': ['src/views/MeterPage.vue', 'src/views/SettingsPage.vue'],
  'e2e/about.spec.ts': ['src/views/MeterPage.vue', 'src/views/ViewerSettingsPage.vue', 'src/views/SettingsPage.vue'],
  'e2e/viewer-host-settings.spec.ts': [
    'src/views/MeterPage.vue',
    'src/views/ViewerSettingsPage.vue',
    'src/views/SettingsPage.vue',
  ],
  'e2e/viewer-settings.spec.ts': ['src/views/MeterPage.vue', 'src/views/ViewerSettingsPage.vue'],
  'e2e/notify.spec.ts': ['src/views/MeterPage.vue', 'src/views/SettingsPage.vue', 'src/views/ViewerSettingsPage.vue'],
  'e2e/push.spec.ts': ['src/views/SettingsPage.vue', 'src/views/ViewerSettingsPage.vue', 'src/lib/push.ts', 'public/sw.js'],
  'e2e/zoom.spec.ts': ['src/views/MeterPage.vue', 'src/views/CharacterPage.vue'],
  'e2e/smoothing.spec.ts': ['src/views/MeterPage.vue', 'src/views/ViewerSettingsPage.vue'],
  'e2e/left-out.spec.ts': ['src/views/MeterPage.vue', 'src/views/AnalysisPage.vue'],
}
/** Changes to these reach every page, or the tests themselves: all specs run. UnoCSS makes one style sheet out of
 * every file's classes, but a class only adds its own rule, so a component's classes reach no other page; its
 * config (shortcuts, theme) reaches them all. */
const ALL = [
  /^package(-lock)?\.json$/,
  /^(vite|uno|playwright)\.config\.ts$/,
  /^tsconfig.*\.json$/,
  /^index\.html$/,
  /^public\//,
  /^src\/assets\//,
  /^src\/dev\/fixture\.ts$/,
  /^e2e\/(lib\.ts|fixtures\/)/,
  /^tools\/affected-e2e\.mjs$/,
  /^\.github\/workflows\//,
]

const changed = execFileSync('git', ['diff', '--name-only', `${base}...HEAD`], { cwd: root, encoding: 'utf8' })
  .split('\n')
  .filter(Boolean)
const specs = Object.keys(SPECS)
const onDisk = execFileSync('git', ['ls-files', 'e2e/*.spec.ts'], { cwd: root, encoding: 'utf8' })
  .split('\n')
  .filter(Boolean)
const unlisted = onDisk.filter((f) => !specs.includes(f))
if (unlisted.length) {
  console.error('specs not listed in tools/affected-e2e.mjs (SPECS):', unlisted.join(' '))
  process.exit(1)
}
if (changed.some((f) => ALL.some((re) => re.test(f)))) {
  console.log('all')
  process.exit(0)
}

// The graph: each module and what it imports (statically, and by import()).
const graph = new Map()
const rel = (id) => relative(root, id.replace(/\?.*$/, '').replace(/^\0/, '')).replaceAll('\\', '/')
await build({
  root,
  logLevel: 'silent',
  build: { write: false, sourcemap: false },
  plugins: [
    {
      name: 'mmk-module-graph',
      generateBundle() {
        for (const id of this.getModuleIds()) {
          const info = this.getModuleInfo(id)
          if (!info) continue
          const from = rel(id)
          const edges = graph.get(from) ?? { static: new Set(), dynamic: new Set() }
          for (const d of info.importedIds) edges.static.add(rel(d))
          for (const d of info.dynamicallyImportedIds) edges.dynamic.add(rel(d))
          graph.set(from, edges)
        }
      },
    },
  ],
})

function reach(starts, dynamic) {
  const seen = new Set()
  const todo = [...starts]
  while (todo.length) {
    const m = todo.pop()
    if (seen.has(m)) continue
    seen.add(m)
    const e = graph.get(m)
    if (!e) continue
    todo.push(...e.static)
    if (dynamic) todo.push(...e.dynamic)
  }
  return seen
}
const frame = reach(['src/main.ts'], false)
if (frame.size < 5) throw new Error('module graph not built: ' + [...frame].join(' '))

const out = []
for (const [spec, pages] of Object.entries(SPECS)) {
  for (const p of pages) if (!existsSync(resolve(root, p))) throw new Error(`${spec}: no ${p}`)
  const mods = new Set([...frame, ...reach(pages, true)])
  if (changed.includes(spec) || changed.some((f) => mods.has(f))) out.push(spec)
}
console.log(out.join('\n'))
