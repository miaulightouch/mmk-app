// The names store's one way to name a piece of gear and to find an item's, rune's or money's icon, for every page that
// shows one (the character page, its rune and equipment plan panels, the items page, the choice of moneys).
import { createPinia, setActivePinia } from 'pinia'
import { describe, expect, it, vi } from 'vitest'
import { t } from '@/lib/i18n'

vi.mock('@/lib/backend', () => ({
  api: {},
  iconUrl: (kind: string, name: string) => `/icons/${kind}/${name}.png`,
  useIconsVersion: () => {},
}))

async function store() {
  setActivePinia(createPinia())
  const { useNamesStore } = await import('@/stores/names')
  const names = useNamesStore()
  names.names = { ...names.names, equipment: { 7: '樣本長劍' } }
  return names
}

describe('the names store', () => {
  it('names a piece of gear as the game does, else by its key with the word for one', async () => {
    const names = await store()
    expect(names.gearName(7)).toBe('樣本長劍')
    expect(names.gearName(8)).toBe(t('character.equipment', { key: 8 }))
    expect(names.gearName(8)).toContain('8')
  })

  it("finds an item's icon among the items, a rune's among the runes, none before the icons are ready or without one", async () => {
    const names = await store()
    expect(names.itemIcon({ icon: 'gem', rune: false })).toBeUndefined()
    names.iconsReady = true
    expect(names.itemIcon({ icon: 'gem', rune: false })).toBe('/icons/item/gem.png')
    expect(names.itemIcon({ icon: 'stone', rune: true })).toBe('/icons/rune/stone.png')
    expect(names.itemIcon({ icon: '', rune: false })).toBeUndefined()
    expect(names.itemIcon(undefined)).toBeUndefined()
  })
})
