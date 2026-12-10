// Which icon a status effect is shown with: the rune's own for the effects a rune puts on (the game draws those with
// a shared category icon), else the one the game shows the effect with; none for an effect the game has none for or
// hides the icon of (`hiddenBuffs`).
import type { GameNames } from '@/types'

export type EffectIcon = { kind: 'rune' | 'buff'; name: string }

export function effectIcon(
  n: Pick<GameNames, 'runeIcons' | 'buffIcons'>,
  key: number,
  hidden: ReadonlySet<number>,
): EffectIcon | null {
  if (!key || hidden.has(key)) return null
  const rune = n.runeIcons?.[key]
  if (rune) return { kind: 'rune', name: rune }
  const buff = n.buffIcons?.[key]
  return buff ? { kind: 'buff', name: buff } : null
}
