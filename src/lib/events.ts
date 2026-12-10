// Backend events → stores. Meter updates are joined as they come and shown once per animation frame.
import { api, listen, readOnly } from '@/lib/backend'
import type { Tail } from '@/lib/tail'
import { useAppStore } from '@/stores/app'
import { useBarterStore } from '@/stores/barter'
import { useCharacterStore } from '@/stores/character'
import { useChatStore } from '@/stores/chat'
import { useMeterStore } from '@/stores/meter'
import { useNamesStore } from '@/stores/names'
import { useNotifyStore } from '@/stores/notify'
import { usePrefsStore } from '@/stores/prefs'
import { useProgressStore } from '@/stores/progress'
import type { BarterTrack, Character, ChatHeard, FightSummary, MeterView, Notification, Prefs, Progress, Status } from '@/types'
import { problemGone, report, showProblem, showStanding } from '@/lib/report'

export async function connect() {
  const app = useAppStore()
  const meter = useMeterStore()
  const names = useNamesStore()
  const prefs = usePrefsStore()
  const progress = useProgressStore()
  const chat = useChatStore()
  const barter = useBarterStore()
  const character = useCharacterStore()
  const notify = useNotifyStore()

  // Which item icons have unknown colours (asked once the icons are ready).
  const loadDyeUnknown = () => void names.loadDyeUnknown().catch(report('dye_unknown_icons'))

  let pending: MeterView | null = null
  let frame = 0
  const show = (v: MeterView) => {
    pending = v
    if (!frame)
      frame = requestAnimationFrame(() => {
        frame = 0
        meter.setLive(pending!)
      })
  }
  // An update that cannot be joined onto what we have (a fight we have not seen whole): fetch the
  // whole fight, once at a time; updates after it join onto it.
  let fetching = false
  function fetchWhole(id: number) {
    if (fetching) return
    fetching = true
    api
      .fight(id)
      .then((v) => {
        const j = v && meter.join(v)
        if (j) show(j)
      })
      .catch(report('fightFetch'))
      .finally(() => (fetching = false))
  }

  await Promise.all([
    listen<Tail>('meter', (t) => {
      const v = meter.join(t)
      if (v) show(v)
      else fetchWhole(t.id)
    }),
    listen<FightSummary[]>('history', (h) => (meter.history = h)),
    listen<Status>('status', (s) => (app.status = s)),
    listen('names', () => names.load()),
    listen('icons', () => {
      names.iconsReady = true
      loadDyeUnknown()
    }),
    listen<Progress>('progress', (p) => (progress.progress = p)),
    listen<ChatHeard>('guild-chat', (h) => chat.hear(h)),
    // A viewer's connection came back: lines said while it was away were sent to no one (lib/web.ts).
    listen('guild-chat-missed', () => chat.missed++),
    listen<Character>('character', (c) => (character.now = c)),
    // A viewer's display preferences are its own (its settings page); only the host's own characters carry over.
    listen<Prefs>('prefs', (p) => (readOnly() ? (prefs.selfNames = p.selfNames) : prefs.applyPrefs(p))),
    // The barter page's list is shared by every device, viewers too.
    listen<BarterTrack>('barter', (b) => barter.apply(b)),
    // A notice, in this device's language; the list again after a reconnect (lib/web.ts).
    listen<Notification>('notify', (n) => notify.hear(n)),
    listen<{ where: string; message: unknown }>('problem', showProblem),
    listen<string>('problem-gone', problemGone),
    // Those standing when a viewer's connection comes back (lib/web.ts).
    listen<{ where: string; message: unknown }[]>('problems', showStanding),
    listen('notices', () => notify.load()),
    // Changed outside the settings page (`MMK.exe --web on|off`).
    listen('config', async () => (app.config = await api.getConfig())),
  ])

  // Problems told before this page listened (later ones come as `problem` and `problem-gone` events).
  const standing = await api.problems().catch(report('problems'))
  if (standing) showStanding(standing)
  app.config = await api.getConfig()
  app.admin = (await api.webRole().catch(report('webRole'))) ?? false
  // Saved by the app; on its first run, what this window starts with is saved.
  const kept = await api.getPrefs()
  if (readOnly()) {
    // A viewer keeps its own display preferences; only the host's own characters carry over.
    if (kept) prefs.selfNames = kept.selfNames
  } else if (kept) prefs.applyPrefs(kept)
  else void prefs.setPrefs({})
  barter.start(await api.getBarter())
  void notify.start()
  void names.load()
  names.iconsReady = await api.iconsReady()
  if (names.iconsReady) loadDyeUnknown()
  app.status = await api.status()
  character.now = (await api.character().catch(report('character'))) ?? null
  meter.history = await api.fights()
  const cur = meter.current
  if (cur) {
    const v = await api.fight(cur.id)
    const j = v && meter.join(v)
    if (j) show(j)
  }
}
