import { beforeEach, describe, expect, it } from 'vitest'
import { drawBreaks } from '@/lib/chart/axes'
import { setLangPref } from '@/lib/i18n'
import type { Theme } from '@/lib/theme'

/** The texts a canvas is asked to draw. */
function drawn(): string[] {
  const out: string[] = []
  const ctx = new Proxy(
    { measureText: (s: string) => ({ width: s.length * 8 }), fillText: (s: string) => out.push(s) },
    { get: (o, k) => (k in o ? o[k as keyof typeof o] : () => {}), set: () => true },
  ) as unknown as CanvasRenderingContext2D
  const theme = { bad: '#ef4444', uiFont: '12px sans-serif' } as unknown as Theme
  drawBreaks(ctx, [[5, 0]], 0, 10, (s) => s * 10, { left: 0, right: 200, top: 0, height: 50 }, theme)
  return out
}

describe('the break mark on a chart', () => {
  beforeEach(() => setLangPref('zh-TW'))

  it('is drawn in the language at the time of drawing', () => {
    expect(drawn()).toEqual(['破'])
    setLangPref('en')
    expect(drawn()).toEqual(['Brk'])
  })
})
