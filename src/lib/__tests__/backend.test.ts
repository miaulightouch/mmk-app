import { describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/backend'

vi.stubGlobal('window', {})
const { iconUrl, useBackend, useIconsVersion } = await import('@/lib/backend')

const backend = (icon: Backend['icon']): Backend => ({
  invoke: async () => undefined as never,
  listen: async () => () => {},
  icon,
  ext: () => '',
})

describe('iconUrl', () => {
  it('is the same URL until the icons are known', () => {
    useBackend(backend((kind, name) => `icon://localhost/${kind}/${name}.png`))
    useIconsVersion('')
    expect(iconUrl('field', 'dimensionhole')).toBe('icon://localhost/field/dimensionhole.png')
  })

  it("differs by the client's icons, so an image of the other service is not kept", () => {
    useBackend(backend((kind, name) => `icon://localhost/${kind}/${name}.png`))
    useIconsVersion('5-11948900-1796178964')
    const tw = iconUrl('field', 'dimensionhole')
    useIconsVersion('5-11958174-1795706534')
    const jp = iconUrl('field', 'dimensionhole')
    expect(tw).toBe('icon://localhost/field/dimensionhole.png?v=5-11948900-1796178964')
    expect(jp).not.toBe(tw)
  })

  it('adds to the query of a viewer', () => {
    useBackend(backend((kind, name) => `/icon/${kind}/${name}.png?k=key`))
    useIconsVersion('a b')
    expect(iconUrl('skill', 'x')).toBe('/icon/skill/x.png?k=key&v=a%20b')
  })
})
