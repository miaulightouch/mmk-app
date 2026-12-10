// The backend over HTTP, for the UI opened from another device: commands are POSTs to /api/<command>,
// events arrive as server-sent events from /api/events. Read-only; the access key comes from the
// opened link (?k=) and is remembered. It is sent in a header, never in an address: what the page loads by address
// (events, icons, an extension's page) goes in with a cookie the app sets for it (`/api/session`).
import type { Backend } from '@/lib/backend'
import { t } from '@/lib/i18n'
import { deviceId } from '@/lib/notify'
import { KeyRejected } from '@/lib/scanLink'
import type { Tail } from '@/lib/tail'
import type { Command } from '@/types'
import { report } from '@/lib/report'

const KEY = 'mmk.webKey'

export async function createWeb(): Promise<Backend> {
  const fromUrl = new URLSearchParams(location.search).get('k')
  if (fromUrl) {
    localStorage.setItem(KEY, fromUrl)
    // Remembered now: off the address bar (and a link copied from it).
    const url = new URL(location.href)
    url.searchParams.delete('k')
    history.replaceState(history.state, '', url.pathname + url.search + url.hash)
  }
  const key = fromUrl || localStorage.getItem(KEY) || ''
  // Before anything is loaded by address. A key refused here is refused for every command too, which says so.
  const session = await fetch('/api/session', { method: 'POST', headers: { 'x-mmk-key': key } }).catch(
    report('web.session'),
  )
  if (session && !session.ok && session.status !== 401) report('web.session')(new Error(`HTTP ${session.status}`))

  const handlers = new Map<string, Set<(payload: unknown) => void>>()
  const fire = (name: string, payload: unknown) => handlers.get(name)?.forEach((h) => h(payload))

  // After a dropped connection the browser reconnects by itself; what changed meanwhile (a fight
  // that ended, say) is fetched again, as events may not come until the next hit. A browser may also
  // give the connection up for good (a phone's browser put in the background, or MMK restarting into a
  // new version as it retries): then it is opened again here, after a pause, and when the page is shown.
  let source: EventSource | null = null
  let lost = false
  let retry = 0
  /** Event names listened for, so a new connection listens for them too. */
  const names = new Set<string>()
  const listenTo = (s: EventSource, name: string) =>
    s.addEventListener(name, (e) => fire(name, JSON.parse((e as MessageEvent).data || 'null')))
  const events = () => {
    if (source) return source
    const s = (source = new EventSource(`/api/events?d=${encodeURIComponent(deviceId())}`))
    for (const name of names) listenTo(s, name)
    s.addEventListener('error', () => {
      lost = true
      if (s.readyState === EventSource.CLOSED) reopen()
    })
    s.addEventListener('open', () => {
      clearTimeout(retry)
      void reloadIfUpdated()
      if (!lost) return
      lost = false
      void catchUp()
    })
    return s
  }
  function reopen(delay = 3000) {
    clearTimeout(retry)
    retry = window.setTimeout(() => {
      if (source?.readyState !== EventSource.CLOSED) return
      source = null
      events()
    }, delay)
  }
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'visible' || !source) return
    void reloadIfUpdated()
    if (source.readyState === EventSource.CLOSED) reopen(0)
  })

  /** What a refused call says: the backend's `Msg` as JSON (the text of anything else, such as a proxy's page). */
  async function refusal(r: Response): Promise<unknown> {
    const text = await r.text()
    try {
      return JSON.parse(text)
    } catch {
      return text
    }
  }

  async function invoke<T>(cmd: Command, args?: Record<string, unknown>) {
    const r = await fetch(`/api/${cmd}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-mmk-key': key },
      body: JSON.stringify(args ?? {}),
    })
    if (r.status === 401) throw new KeyRejected(t('viewer.wrongKey'))
    if (!r.ok) throw await refusal(r)
    return (await r.json()) as T
  }

  // MMK updated while this page was open (its script file name changes with every build): load the new one.
  async function reloadIfUpdated() {
    const script = (html: ParentNode) =>
      html.querySelector<HTMLScriptElement>('script[type="module"][src]')?.getAttribute('src')
    const mine = script(document)
    if (!mine) return
    try {
      const html = await (await fetch('./', { cache: 'no-store' })).text()
      const theirs = script(new DOMParser().parseFromString(html, 'text/html'))
      if (theirs && theirs !== mine) location.reload()
    } catch (e) {
      // Checked again on the next reconnect.
      report('web.reloadCheck')(e)
    }
  }

  async function catchUp() {
    try {
      fire('status', await invoke('status'))
      // MMK may have started again to follow the other service (the language can follow it).
      fire('region', await invoke('region_info'))
      const prefs = await invoke('get_prefs')
      if (prefs) fire('prefs', prefs)
      const barter = await invoke('get_barter')
      if (barter) fire('barter', barter)
      // MMK may have started again following the game's other service meanwhile: its names, icons and
      // characters are that service's, and were told while this page was away.
      fire('names', null)
      if (await invoke<boolean>('icons_ready')) fire('icons', null)
      fire('progress', await invoke('progress'))
      // Our character, the settings (a page on another device may have changed them) and the guild chat heard while
      // away: their events were sent to no one.
      fire('character', await invoke('character'))
      fire('config', null)
      fire('guild-chat-missed', null)
      // Kept files found not to read or open while away (MMK may have started again).
      for (const p of await invoke<unknown[]>('kept_problems')) fire('problem', p)
      // Notices sent while away.
      fire('notices', null)
      const history = await invoke<{ id: number; current: boolean }[]>('fights')
      fire('history', history)
      const cur = history.find((h) => h.current)
      if (cur) {
        const v = await invoke<Tail | null>('fight', { id: cur.id })
        if (v) fire('meter', v)
      }
    } catch (e) {
      // The next reconnect tries again.
      report('web.meter')(e)
    }
  }

  void upgrade(key, invoke)

  return {
    readOnly: true,
    invoke,
    listen: async <T>(name: string, cb: (payload: T) => void) => {
      const h = cb as (payload: unknown) => void
      let set = handlers.get(name)
      if (!set) {
        handlers.set(name, (set = new Set()))
        names.add(name)
        listenTo(events(), name)
      }
      set.add(h)
      return () => set.delete(h)
    },
    icon: (kind, name) => `/icon/${kind}/${name}.png`,
    ext: (id, path) => `/ext/${id}/${path}`,
  }
}

/** Over http, move to https on the tailnet when this device can reach it there: only a secure page keeps a phone's
 * screen on. The server names the place (this PC's Tailscale name); the page checks it answers before going. */
async function upgrade(key: string, invoke: <T>(cmd: Command) => Promise<T>) {
  if (location.protocol !== 'http:' || window.isSecureContext) return
  const origin = (await invoke<string | null>('web_https').catch(report('web_https'))) ?? null
  if (!origin || !/^https:\/\/[a-z0-9-]+\.[a-z0-9-]+\.ts\.net:\d+$/.test(origin)) return
  try {
    await fetch(`${origin}/`, { mode: 'no-cors', cache: 'no-store' })
  } catch (e) {
    // Not reachable from this device: stay on http.
    return report('web.httpsReach')(e)
  }
  const to = new URL(location.pathname + location.search + location.hash, origin)
  if (key) to.searchParams.set('k', key)
  location.replace(to.href)
}
