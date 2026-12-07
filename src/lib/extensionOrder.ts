// The order the extensions' preprocessors and middleware run in, as the settings show and change it.
import type { ExtensionInfo, HookInfo, HookKind } from '@/lib/extensions'

export interface ChainEntry {
  hook: HookInfo
  ext: ExtensionInfo
}

/**
 * The hooks of `kind`, in the order they run as the app orders them (mmk-ext `Host::set_order`): those `keys` names
 * first, in that order; the others after, in load order (the list's, then as registered).
 */
export function chain(list: ExtensionInfo[], kind: HookKind, keys: string[]): ChainEntry[] {
  const all = list
    .filter((e) => e.enabled && !e.error)
    .flatMap((ext) => ext.hooks.filter((h) => h.kind === kind).map((hook) => ({ hook, ext })))
  const at = (k: string) => {
    const i = keys.indexOf(k)
    return i < 0 ? all.length + keys.length : i
  }
  return all
    .map((c, i) => ({ c, i }))
    .sort((a, b) => at(a.c.hook.key) - at(b.c.hook.key) || a.i - b.i)
    .map((x) => x.c)
}

/**
 * The order to keep after moving the hook at `from` in `shown` (keys, as they run) to `to`: those shown, in their new
 * order, then those `keys` names that are not shown (of an extension turned off or gone), as they were.
 */
export function moved(shown: string[], keys: string[], from: number, to: number): string[] {
  const s = [...shown]
  const [k] = s.splice(from, 1)
  s.splice(Math.max(0, Math.min(to, s.length)), 0, k!)
  return [...s, ...keys.filter((k) => !shown.includes(k))]
}
