// UnoCSS: Tailwind's rules (presetWind4), also written as attributes (presetAttributify, e.g. `<div flex="~ col" gap-2>`).
// Templates use the preset's scales as they are; what is ours is below: the colors by meaning (each one a color of
// Tailwind's palette), the fonts, the `short` window, and a few shortcuts for the controls every page shares.
// Canvas charts read the same colors from the page (src/lib/theme.ts).
import { defineConfig, presetAttributify, presetWind4, transformerDirectives, transformerVariantGroup } from 'unocss'
import { type Theme, theme as wind4 } from 'unocss/preset-wind4'

const tw = wind4.colors as Record<string, Record<number, string>> & { white: string }

/** A palette color as #rrggbb: canvas code mixes and fades colors by their hex (src/lib/theme.ts). */
function hex(c: string): string {
  if (c.startsWith('#')) return c.length === 4 ? '#' + [...c.slice(1)].map((x) => x + x).join('') : c
  const m = /^oklch\(([\d.]+)%\s+([\d.]+)\s+([\d.]+)\)$/.exec(c)
  if (!m) throw new Error(`not a palette color: ${c}`)
  const L = Number(m[1]) / 100
  const C = Number(m[2])
  const h = (Number(m[3]) * Math.PI) / 180
  const a = C * Math.cos(h)
  const b = C * Math.sin(h)
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3
  const mm = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3
  const lin = [
    4.0767416621 * l - 3.3077115913 * mm + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * mm - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * mm + 1.707614701 * s,
  ]
  const gamma = (x: number) => (x <= 0.0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - 0.055)
  return '#' + lin.map((x) => Math.round(Math.min(1, Math.max(0, gamma(x))) * 255).toString(16).padStart(2, '0')).join('')
}

/** Colors by meaning. */
const palette = {
  transparent: 'transparent',
  current: 'currentColor',
  white: '#ffffff',
  black: '#000000',
  // surfaces, darkest first
  bg: tw.zinc[950],
  panel: tw.zinc[900],
  raised: tw.zinc[800],
  hover: tw.zinc[700],
  // lines
  line: tw.zinc[800],
  'line-strong': tw.zinc[700],
  grid: tw.zinc[800],
  // text
  text: tw.zinc[200],
  strong: tw.white,
  muted: tw.zinc[400],
  faint: tw.zinc[600],
  chip: tw.zinc[300],
  knob: tw.zinc[200],
  // meaning
  accent: tw.amber[400],
  'accent-hover': tw.amber[300],
  'accent-2': tw.orange[500],
  'on-accent': tw.amber[950],
  self: tw.blue[400],
  'on-self': tw.blue[950],
  good: tw.emerald[400],
  warn: tw.yellow[400],
  // Text on warn (the status bar's warning).
  'on-warn': tw.yellow[950],
  // Errors, and targets broken.
  bad: tw.red[400],
  // Text on bad (the status bar's failure line).
  'on-bad': tw.red[950],
  // The minimap's marks: chests and quest orbs.
  chest: tw.amber[500],
  orb: tw.sky[400],
  // The game's own character HUD (the round portrait at the top left of the screen). The level disc: the client's
  // MysticPointLevelBgColor (66, 211, 255) in its player profile slot prefab (TW client of 2026-11-25); the game uses
  // it while Mystic Points fill the arc, and an orange (ExpLevelBg, 255, 186, 0) while experience does. Which one
  // applies is decided in code we cannot read: the app shows the first (INFERRED from a level-85 character, the
  // only one seen). The portrait frame: sampled from a TW screenshot (2026-12-10); it is a sprite, no color value.
  'hud-level': '#42d3ff',
  'hud-frame': '#1d2229',
  // Series: actors in this order (our own character is `self`), and a fight's skills; `series-other` for the rest.
  series: {
    1: tw.amber[400],
    2: tw.emerald[400],
    3: tw.purple[400],
    4: tw.pink[400],
    5: tw.teal[400],
    6: tw.yellow[300],
    7: tw.orange[400],
    8: tw.lime[400],
    9: tw.indigo[400],
    10: tw.fuchsia[400],
    other: tw.gray[500],
  },
}
const toHex = (o: Record<string, unknown>): Record<string, unknown> =>
  Object.fromEntries(Object.entries(o).map(([k, v]) => [k, typeof v === 'string' ? (v.startsWith('#') || v.startsWith('oklch') ? hex(v) : v) : toHex(v as Record<string, unknown>)]))

export default defineConfig({
  presets: [
    // Every theme value becomes a variable on :root, so the canvas charts can read the colors.
    presetWind4({ preflights: { theme: true } }),
    // Component props that share a name with a utility are left alone.
    presetAttributify({ ignoreAttributes: ['size', 'name', 'kind', 'label', 'title', 'type', 'role', 'value', 'width', 'height', 'position', 'side', 'align', 'orientation', 'as'] }),
  ],
  transformers: [transformerDirectives(), transformerVariantGroup()],
  extendTheme: (theme: Theme) => ({
    ...theme,
    colors: toHex(palette),
    font: {
      ...theme.font,
      sans: '"Segoe UI", "Microsoft JhengHei UI", "Microsoft JhengHei", system-ui, sans-serif',
      mono: '"Cascadia Mono", Consolas, ui-monospace, monospace',
    },
  }),
  variants: [
    // The window's width as the page sees it: what the window has, over the page zoom (src/lib/zoom.ts sets
    // data-bp on <html>: the breakpoints reached; and data-short). A media query would not follow the zoom.
    // Ahead of the preset's own sm: md: lg: xl: max-sm:, which would take these names.
    {
      name: 'zoomed-breakpoints',
      order: -1,
      match: (matcher) => {
        const m = /^(max-)?(sm|md|lg|xl):/.exec(matcher)
        if (!m) return matcher
        const reached = `[data-bp~='${m[2]}']`
        return { matcher: matcher.slice(m[0].length), selector: (s) => `:root${m[1] ? `:not(${reached})` : reached} ${s}` }
      },
    },
    // A phone held sideways: little height; laid out like a narrow window (src/lib/media.ts). Written with more
    // weight than the width variants, so it wins over them.
    (matcher) => {
      if (!matcher.startsWith('short:')) return matcher
      return { matcher: matcher.slice(6), selector: (s) => `:root[data-short][data-short] ${s}` }
    },
  ],
  shortcuts: {
    // Panels: a card, and the row of its title and tools.
    card: 'bg-panel border border-line rounded-xl min-h-0',
    'card-head': 'flex items-center justify-between gap-2 px-3 pt-2 pb-1 short:(px-2 pt-1 pb-0.5)',
    'card-title': 'text-sm font-semibold text-muted tracking-wide whitespace-nowrap',
    // Buttons: plain, the main action, and an icon alone.
    btn: 'inline-flex items-center justify-center gap-1 rounded-lg border border-line bg-raised px-3 py-1 text-text cursor-pointer hover:(border-line-strong bg-hover) active:translate-y-px disabled:(opacity-50 cursor-default) focus-visible:(outline-2 outline-accent/60) max-sm:px-2',
    'btn-primary': 'btn border-accent bg-accent text-on-accent font-semibold hover:(border-accent-hover bg-accent-hover)',
    'btn-icon': 'btn px-2 pointer-coarse:(min-w-8 min-h-8)',
    'btn-ghost': 'inline-flex items-center justify-center rounded-lg text-muted cursor-pointer hover:text-text focus-visible:(outline-2 outline-accent/60)',
    // The side menu's pages (components/SideNav.vue); the page shown is marked by a bar at the edge.
    'nav-item':
      'relative flex items-center gap-3 rounded-lg text-muted whitespace-nowrap cursor-pointer hover:(bg-raised text-text) focus-visible:(outline-2 outline-accent/60) aria-[current=page]:(bg-raised text-accent) aria-[current=page]:before:(content-empty absolute -left-2 inset-y-2.5 w-0.75 rounded-r-full bg-accent)',
    // Tabs: one look on every page. A row (`tab-bar`, full width of what holds it) of equal items, the one shown marked by a bar under it.
    'tab-bar': 'flex gap-0.5 px-2 py-0.5 bg-panel border-b border-line overflow-x-auto',
    'tab-item':
      'relative flex-1 rounded-lg px-3 py-1 text-center text-sm whitespace-nowrap text-muted cursor-pointer hover:(bg-raised text-text) focus-visible:(outline-2 outline-accent/60) aria-[selected=true]:(bg-raised text-text font-semibold) aria-[selected=true]:before:(content-empty absolute bottom-0 inset-x-3 h-0.5 rounded-full bg-accent)',
    // Text fields.
    field: 'rounded-lg border border-line bg-bg px-2 py-1 text-text min-w-0 focus:(outline-2 outline-accent/40 border-accent) disabled:opacity-50',
    // What a time chart's tip, and the status bar's details, sit on.
    pop: 'bg-bg border border-line rounded-lg text-xs',
    empty: 'text-muted text-sm px-3 py-2',
    hint: 'text-xs text-muted',
  },
})
