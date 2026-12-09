// The tile an item's picture sits on, in the game's way: its colour is the item's rarity, so a dark picture still shows
// (on black it does not). These are the game's colours, not the app's palette: the one place they are set.
//
// The ranks, lowest first, are the game's own (its filter buttons: 一般, 高級, 稀有, 菁英, 史詩, 傳說, 神話, 獨特). The
// colours are SAMPLED FROM SCREENSHOTS of the game (the colour of each rank's button), not read from the client's files,
// so they are close, not exact. Where an item's rarity is not known (equipment and socketables today: no field of their
// tables is confirmed to hold it) the tile is a neutral grey.
import type { CSSProperties } from 'vue'
import type { Rarity } from '@/types'

const NEUTRAL = '#6b7078'

const COLOR: Record<Rarity, string> = {
  unknown: NEUTRAL,
  common: '#9aa0a6',
  uncommon: '#6fbc8d',
  rare: '#7aa1d1',
  elite: '#a97fff',
  epic: '#f769c3',
  legendary: '#f98b4f',
  mythic: '#e2c14f',
  unique: '#f7ebc3',
}

const mix = (c: string, share: number) => `color-mix(in srgb, ${c} ${share}%, #17181b)`

/** The tile for an item of this rarity (not told: neutral). */
export function tileStyle(rarity?: Rarity): CSSProperties {
  const c = COLOR[rarity ?? 'unknown']
  return { background: `linear-gradient(155deg, ${mix(c, 62)}, ${mix(c, 34)})`, borderColor: c }
}
