import { describe, expect, it, vi } from 'vitest'

// The page as a viewer opens it: over https (no upgrade to try), no key in the address.
vi.stubGlobal('location', { search: '', protocol: 'https:', href: 'https://pc/', pathname: '/', hash: '' })
vi.stubGlobal('window', { isSecureContext: true, setTimeout, clearTimeout })
vi.stubGlobal('document', { addEventListener: () => {}, querySelector: () => null })
vi.stubGlobal('localStorage', { getItem: () => 'key', setItem: () => {} })

class FakeSource {
  static CLOSED = 2
  static last: FakeSource
  readyState = 1
  private handlers = new Map<string, ((e: unknown) => void)[]>()
  constructor(url: string) {
    FakeSource.last = this
    requests.push({ url })
  }
  addEventListener(name: string, h: (e: unknown) => void) {
    this.handlers.set(name, [...(this.handlers.get(name) ?? []), h])
  }
  emit(name: string, payload: unknown = null) {
    for (const h of this.handlers.get(name) ?? []) h({ data: JSON.stringify(payload) })
  }
}
vi.stubGlobal('EventSource', FakeSource)

const answers: Record<string, unknown> = {
  web_https: null,
  status: { state: 'live' },
  get_config: {},
  icons_ready: true,
  progress: { characters: [] },
  fights: [],
  character: { name: 'Mira' },
  problems: [],
}
const asked: string[] = []
/** Every address the page asked for, and the key header it gave, in order. */
const requests: { url: string; key?: string }[] = []
vi.stubGlobal(
  'fetch',
  vi.fn(async (url: string, init?: { headers?: Record<string, string> }) => {
    requests.push({ url, key: init?.headers?.['x-mmk-key'] })
    const cmd = url.replace('/api/', '')
    asked.push(cmd)
    return { ok: true, json: async () => answers[cmd] ?? null, text: async () => '' }
  }),
)

const { createWeb } = await import('@/lib/web')
const { problems, report, watchProblems } = await import('@/lib/report')

describe('a viewer whose connection comes back', () => {
  it('reads names, icons and characters again: MMK may follow the other service now', async () => {
    const web = await createWeb()
    const got: string[] = []
    for (const name of ['names', 'icons', 'progress', 'history']) await web.listen(name, () => got.push(name))
    const s = FakeSource.last
    s.emit('error')
    s.emit('open')
    await vi.waitFor(() => expect(got).toContain('history'))
    expect(got).toEqual(['names', 'icons', 'progress', 'history'])
    expect(asked).toEqual(expect.arrayContaining(['icons_ready', 'progress', 'fights']))
  })

  it('reads our character, the settings and the guild chat again: their events were sent to no one meanwhile', async () => {
    const web = await createWeb()
    const got: [string, unknown][] = []
    for (const name of ['character', 'config', 'guild-chat-missed', 'history'])
      await web.listen(name, (p) => got.push([name, p]))
    const s = FakeSource.last
    s.emit('error')
    s.emit('open')
    await vi.waitFor(() => expect(got.map((g) => g[0])).toContain('history'))
    expect(got).toEqual(
      expect.arrayContaining([
        ['character', { name: 'Mira' }],
        ['config', null],
        ['guild-chat-missed', null],
      ]),
    )
    expect(asked).toContain('character')
  })

  /** The page's problems as lib/events.ts wires them (`watchProblems`), over this viewer's connection; resolves once
   * the first answer is shown. */
  async function watched() {
    problems.value = []
    const web = await createWeb()
    let caughtUp = 0
    await web.listen('history', () => caughtUp++)
    await watchProblems(web.listen, () => web.invoke('problems'))
    const s = FakeSource.last
    /** Lost and back; resolves once it has caught up. */
    const away = async () => {
      const n = caughtUp
      s.emit('error')
      s.emit('open')
      await vi.waitFor(() => expect(caughtUp).toBe(n + 1))
      // The problems are asked for after `problems-missed` (fired before `history`): let that answer land.
      await vi.waitFor(() => expect(asked.filter((a) => a === 'problems').length).toBeGreaterThan(0))
      await new Promise((r) => setTimeout(r, 0))
    }
    return { s, away }
  }

  it('is told the problems standing when it starts: kept files found not to read before it opened', async () => {
    answers.problems = [
      { where: 'kept:config.json', message: { key: 'err.kept.setAside', params: { file: 'config.json' } } },
    ]
    await watched()
    expect(problems.value.map((p) => p.where)).toEqual(['kept:config.json'])
    answers.problems = []
  })

  it('drops a problem the app says is over, and keeps the others', async () => {
    const { s } = await watched()
    s.emit('problem', { where: 'startLive', message: 'no capture driver' })
    s.emit('problem', { where: 'err.progress.unwritable', message: { key: 'err.progress.unwritable' } })
    s.emit('problem-gone', 'startLive')
    expect(problems.value.map((p) => p.where)).toEqual(['err.progress.unwritable'])
  })

  it('drops a problem told before it went away that ended while it was away', async () => {
    const { s, away } = await watched()
    s.emit('problem', { where: 'startLive', message: 'no capture driver' })
    expect(problems.value.map((p) => p.where)).toEqual(['startLive'])
    // Lost; meanwhile the capture started (its problem-gone went to no one); back.
    await away()
    expect(problems.value).toEqual([])
  })

  it('shows a problem told while it was away, and keeps what the page found itself', async () => {
    const { away } = await watched()
    report('web.meter', { show: true })(new Error('timed out'))
    answers.problems = [{ where: 'err.progress.unwritable', message: { key: 'err.progress.unwritable' } }]
    await away()
    expect(problems.value.map((p) => p.where)).toEqual(['web.meter', 'err.progress.unwritable'])
    answers.problems = []
  })

  it('drops a problem it was given on coming back once that one ends while it is away again', async () => {
    const { away } = await watched()
    answers.problems = [{ where: 'startLive', message: 'no capture driver' }]
    await away()
    expect(problems.value.map((p) => p.where)).toEqual(['startLive'])
    // Over while it was away the second time: its problem-gone went to no one.
    answers.problems = []
    await away()
    expect(problems.value).toEqual([])
  })

  it('does not say icons are ready when the app has none yet', async () => {
    answers.icons_ready = false
    const web = await createWeb()
    const got: string[] = []
    for (const name of ['names', 'icons', 'history']) await web.listen(name, () => got.push(name))
    const s = FakeSource.last
    s.emit('error')
    s.emit('open')
    await vi.waitFor(() => expect(got).toContain('history'))
    expect(got).not.toContain('icons')
  })
})

describe('the key', () => {
  it('is never in an address: commands send it in a header, and a cookie is asked for before events are opened', async () => {
    requests.length = 0
    const web = await createWeb()
    await web.listen('status', () => {})
    await web.invoke('status')
    expect(requests[0]).toEqual({ url: '/api/session', key: 'key' })
    expect(requests.find((r) => r.url.startsWith('/api/events'))).toBeDefined()
    expect(requests.find((r) => r.url === '/api/status')?.key).toBe('key')
    const addresses = [...requests.map((r) => r.url), web.icon('item', 'x'), web.ext('e', 'index.html')]
    for (const a of addresses) expect(new URL(a, 'https://pc/').searchParams.has('k'), a).toBe(false)
  })
})
