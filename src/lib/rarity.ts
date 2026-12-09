// The tile an item's picture sits on, in the game's way: its colour is the item's rarity, so a dark picture still shows
// (on black it does not). These are the game's colours, not the app's palette: the one place they are set.
//
// The colours are APPROXIMATE: none was read from the client (its frame pictures are not extracted); they are chosen to
// tell the ranks apart. What is known is the order, common up to legendary. Where an item's rarity is not known (every
// piece of equipment today: the client's equipment table holds none we could confirm) the tile is the neutral grey,
// and mythic and unique (their rank is not known) are each a grey of their own, not a rank.
import type { CSSProperties } from 'vue'
import type { Rarity } from '@/types'

const NEUTRAL = '#6b7078'

const COLOR: Record<Rarity, string> = {
  unknown: NEUTRAL,
  common: '#9aa0a6',
  uncommon: '#4caf50',
  rare: '#3d8bff',
  elite: '#12b5c4',
  epic: '#a855f7',
  legendary: '#f59e0b',
  // Their rank is not known: a warm grey and a cool grey, neither a colour of the ranks.
  mythic: '#8a7a68',
  unique: '#667788',
}

const mix = (c: string, share: number) => `color-mix(in srgb, ${c} ${share}%, #17181b)`

/** The tile for an item of this rarity (not told: neutral). */
export function tileStyle(rarity?: Rarity): CSSProperties {
  const c = COLOR[rarity ?? 'unknown']
  return { background: `linear-gradient(155deg, ${mix(c, 62)}, ${mix(c, 34)})`, borderColor: c }
}
