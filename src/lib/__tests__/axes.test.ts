import { beforeEach, describe, expect, it } from 'vitest'
import { drawBreaks, drawXLabels, labelEvery } from '@/lib/chart/axes'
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

describe('time labels along a chart', () => {
  it('are a round number of seconds apart, as close as the label and its gap allow', () => {
    // 29 px labels with a 14 px gap: 43 px.
    expect(labelEvery(32, 29, 14)).toBe(2) // 64 px
    expect(labelEvery(22, 29, 14)).toBe(2) // 44 px
    expect(labelEvery(21, 29, 14)).toBe(5) // 2 s is 42 px: too close
    expect(labelEvery(50, 29, 14)).toBe(1)
    expect(labelEvery(43, 29, 14)).toBe(1) // exactly enough
    expect(labelEvery(1, 29, 14)).toBe(60)
  })

  it('past the longest round interval, are whole multiples of it', () => {
    expect(labelEvery(0.05, 29, 14)).toBe(1200) // 860 s
    expect(labelEvery(0.03, 29, 14)).toBe(1800) // 1433 s
    expect(labelEvery(0.01, 29, 14)).toBe(4800) // 4300 s
  })

  /** The labels drawn across `px` px for `from`..`to` s, digits 7 px wide. */
  function labels(px: number, from: number, to: number): string[] {
    const out: string[] = []
    const ctx = new Proxy(
      { measureText: (s: string) => ({ width: s.length * 7 }), fillText: (s: string) => out.push(s) },
      { get: (o, k) => (k in o ? o[k as keyof typeof o] : () => {}), set: () => true },
    ) as unknown as CanvasRenderingContext2D
    const theme = { numFont: '12px monospace', muted: '#999' } as unknown as Theme
    drawXLabels(ctx, from, to, (s) => ((s - from) * px) / (to - from), 0, theme)
    return out
  }

  it('leave room for longer labels', () => {
    // 5-character labels (35 px): 70 px apart at least, so 2 s at 32 px/s is too close.
    expect(labels(320, 600, 610)).toEqual(['10:00', '10:05', '10:10'])
    // From 9:58 the first labels are 4 characters, but 10:00 on are 5: measured by the longest, 70 px, not 56.
    expect(labels(128, 598, 602)).toEqual(['10:00']) // 32 px/s
  })

  it('get fewer as the plot narrows, whatever the seconds shown', () => {
    // 4-character labels (28 px) with as much free between them: 56 px apart at least.
    expect(labels(320, 40, 50)).toEqual(['0:40', '0:42', '0:44', '0:46', '0:48', '0:50']) // 32 px/s: 64 px
    expect(labels(330, 40, 55)).toEqual(['0:40', '0:45', '0:50', '0:55']) // 22 px/s: 2 s would be 44 px
    // 60 px/s: every second.
    expect(labels(900, 40, 55)).toEqual(['0:40', '0:41', '0:42', '0:43', '0:44', '0:45', '0:46', '0:47', '0:48', '0:49', '0:50', '0:51', '0:52', '0:53', '0:54', '0:55'])
  })
})
