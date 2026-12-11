// Browser-only stand-in for the backend that answers with saved fights the app really produced (vite dev server
// only: `npm run dev:ui`, and the UI's end-to-end tests, e2e/). Each fight is e2e/fixtures/<id>.json, written from a record
// file by src-tauri/src/e2e_fixtures.rs and made anonymous by tools/e2e-fixtures.mjs; names.json holds made-up
// names for the (renumbered) game keys those fights use, none of the game's names or keys.
//
// ?fixture=102,123     the saved fights there are
// &live=106            this one played as the live fight, from its start (&speed=4: four times its pace)
// &viewer              a page opened from another device (the phone's remote view)
// &hostSettings        the viewer has the admin key (changes the host's settings)
// &oldui               the viewer's page is of an older build than its host
// &captures            as if recordings were left in their folder
// With no ?fixture (the dev server opened as it is): a few saved fights and a live one (DEFAULT).
import { SAMPLE_DYE_UNKNOWN, SAMPLE_EQUIPMENT_ICONS, SAMPLE_EQUIPMENT_NAMES, sampleCharacter } from '@/dev/character'
import { queryChat, sampleChat, sampleGuilds } from '@/dev/chat'
import { deviceLang, sampleNotices, TRY_WORDS } from '@/dev/notify'
import {
  RULES_AT,
  SAMPLE_BARTER_SHOPS,
  SAMPLE_MISSIONS,
  SAMPLE_RECORD_NAMES,
  sampleProgress,
  withSameName,
  type SampleKind,
} from '@/dev/progress'
import PROGRESS_NOW from '@/dev/progress-now.json'
import type { Backend } from '@/lib/backend'
import { UI_COMMIT } from '@/lib/build'
import { TABLES } from '@/lib/localeText'
import { DEFAULT_CONFIG } from '@/types'
import type {
  AlterStationState,
  BarterPurchaseState,
  BarterShop,
  BarterTrack,
  Character,
  ChatGuilds,
  ChatLine,
  InventoryState,
  ChatQuery,
  Language,
  Notification,
  Channel,
  Command,
  Config,
  FightSummary,
  GameNames,
  HitLog,
  MeterView,
  Prefs,
  Progress,
  ProgressNow,
  ReplayFrame,
  Status,
  Subscription,
  TimelineDetail,
} from '@/types'

// Real progress and names copied from an install (src/dev/local/, never committed), for previews; else the samples.
const local = import.meta.glob<{ default: unknown }>('./local/*.json', { eager: true })
// Real guild chat (src/dev/local/chat.json: `{ guilds, lines }`, as the two answers of the backend): shown in place of the samples.
const LOCAL_CHAT = local['./local/chat.json']?.default as { guilds: ChatGuilds; lines: Record<string, ChatLine[]> } | undefined
const LOCAL_PROGRESS = local['./local/progress.json']?.default as Progress | undefined
const LOCAL_NAMES = local['./local/names.json']?.default as Partial<GameNames> | undefined
// Our character as an install saw it (src/dev/local/character.json): shown in place of the sample.
const LOCAL_CHARACTER = local['./local/character.json']?.default as Character | undefined
// Real barter shops and what a character bought (src/dev/local/barter.json): shown in place of the samples.
const LOCAL_BARTER = local['./local/barter.json']?.default as
  | {
      shops: BarterShop[]
      dailyReset: number
      weeklyReset: number
      purchases: BarterPurchaseState[]
      inventory?: InventoryState
    }
  | undefined
// Real altering queues as told at `t` (src/dev/local/altering.json, from mmk-cli altering --dump), with their names:
// shown in place of the samples, moved in time so that `t` is now.
const LOCAL_ALTERING = local['./local/altering.json']?.default as
  { t: number; names: Pick<GameNames, 'alteringItems' | 'alteringFacilities'>; altering: AlterStationState } | undefined
/** The guild chat the stand-in answers with (src/dev/chat.ts). */
const CHAT: Record<string, ChatLine[]> = LOCAL_CHAT?.lines ?? {
  '1': sampleChat(450),
  '2': sampleChat(40, Date.UTC(2026, 11, 7, 12, 0)),
  '3': sampleChat(40, Date.UTC(2026, 11, 8, 11, 0)),
  '0': sampleChat(12, Date.UTC(2026, 11, 3, 12, 0)),
}

/** One fight, as the app answers for it. */
export interface Fixture {
  summary: FightSummary
  /** The fight played again, every couple of seconds up to its end (`replay_view`). */
  frames: ReplayFrame[]
  detail: TimelineDetail
  /** Hits of a few players, each with their pets (`fight_hits`). */
  hits: { who: number[]; log: HitLog }[]
}

/** Where the page asks for a game icon: the tests answer with a PNG as the app does (e2e/lib.ts), a little later, as
 * an image off the network arrives after the page is laid out. Elsewhere none loads (the icon is hidden, as a
 * broken one is). */
const ICONS = '/__e2e_icon/'

/** What the page shows when the address names no fights. */
const DEFAULT = { fixture: '102,3,123,200', live: '106' }

/** The panels' settings the page's address asks for (see `overlay` in `createFixture`). */
function overlayFixture(): Config['overlay'] {
  const params = new URLSearchParams(location.search)
  const d = DEFAULT_CONFIG.overlay
  const on = params.has('overlayAll') ? ['minimap', 'meter', 'altering'] : (params.get('overlayOn')?.split(',') ?? [])
  const marks = !params.has('minimapOn')
  if (params.has('minimapOn')) on.push('minimap')
  return {
    ...d,
    minimap: { ...d.minimap, on: on.includes('minimap'), chests: marks, orbs: marks },
    meter: { ...d.meter, on: on.includes('meter') },
    altering: { ...d.altering, on: on.includes('altering') },
  }
}

export async function createFixture(): Promise<Backend> {
  const params = new URLSearchParams(location.search)
  if (!params.has('fixture')) for (const [k, v] of Object.entries(DEFAULT)) if (!params.has(k)) params.set(k, v)
  const base = '/e2e/fixtures/'
  const get = <T>(file: string) =>
    fetch(base + file, { cache: 'no-store' }).then((r) => {
      if (!r.ok) throw new Error(`fixture ${file}: HTTP ${r.status}`)
      return r.json() as Promise<T>
    })
  const ids = (params.get('fixture') || '').split(',').filter(Boolean).map(Number)
  const liveId = params.has('live') ? Number(params.get('live')) : null
  const speed = Number(params.get('speed') || 1)
  const all = [...new Set([...ids, ...(liveId === null ? [] : [liveId])])]
  const [names, ...loaded] = await Promise.all([
    get<GameNames>('names.json'),
    ...all.map((id) => get<Fixture>(`${id}.json`)),
  ])
  const fights = new Map(all.map((id, i) => [id, loaded[i]!]))
  const fight = (id: number) => {
    const f = fights.get(id)
    if (!f) throw { key: 'err.fight.notFound', params: {} }
    return f
  }

  const handlers: Record<string, ((p: unknown) => void)[]> = {}
  /** Notices sent since the page opened (kept, as the app keeps them, for the list asked for after). */
  const sent: Notification[] = []
  const emit = (name: string, payload: unknown) => {
    if (name === 'notify') sent.unshift(payload as Notification)
    ;(handlers[name] || []).forEach((h) => h(payload))
  }
  // For the UI's tests: the host says something the page did not ask for (the service followed changed).
  ;(window as unknown as { __fixtureEmit: typeof emit }).__fixtureEmit = emit
  let config: Config = {
    ...DEFAULT_CONFIG,
    device: 'fixture',
    deviceDescription: 'Fixture',
    saveCaptures: false,
    webAdmin: params.has('hostSettings'),
    extensions: true,
    // The panels over the game (#/overlay/stage): all on (`overlayAll`), or those listed (`overlayOn=meter,altering`);
    // the minimap with everything it can mark, or as it comes (`minimapOn`: chests and orbs off).
    overlay: overlayFixture(),
  }
  // The display preferences and the barter list, kept apart from the settings as the app does.
  let keptPrefs: Prefs | null = null
  let keptBarter: BarterTrack | null = null
  const usage = { appCpu: 0.1, webviewCpu: 0.4, appMb: 9, webviewMb: 70, webviewProcs: 4 }
  let state: Status['state'] = liveId === null ? 'idle' : 'live'
  const status = (): Status => ({
    state,
    source: 'fixture',
    error: null,
    packets: 0,
    frames: 0,
    messages: 0,
    flows: 0,
    dropped: 0,
    gaps: 0,
    latencyAvgMs: 0.04,
    latencyMaxMs: 0.2,
    inCombat: state === 'live',
    // `?unidentified`: the game's traffic is read and whose account it is is not known yet.
    profile: { known: !params.has('unidentified'), name: params.has('unidentified') ? '' : 'Tester' },
    unidentified: params.has('unidentified'),
    // `?warn`: what the bar shows when recording fails.
    warnings: params.has('warn')
      ? [{ kind: 'recording', detail: 'disk full' }]
      : params.has('drift')
        ? [{ kind: 'drifted', detail: '2' }]
        : [],
    unreadable: 0,
    // `?coreResets`: the core started over twice after faults of its own (CoreReset).
    coreResets: params.has('coreResets') ? 2 : 0,
    usage,
  })

  /** The live fight's view so far; null before it starts and once it is saved. */
  let live: MeterView | null = null
  const saved = () =>
    [...fights.values()].filter((f) => f.summary.id !== liveId || state !== 'live').map((f) => f.summary)
  const history = () => saved().sort((a, b) => a.start - b.start)

  /** The live fight's frames sent as the app sends its updates, at their pace (times `speed`). */
  async function play() {
    const f = fight(liveId!)
    const t0 = performance.now()
    for (const fr of f.frames) {
      const wait = (fr.at * 1000) / speed - (performance.now() - t0)
      if (wait > 0) await new Promise((r) => setTimeout(r, wait))
      live = fr.view
      emit('meter', live)
      emit('status', status())
    }
    state = 'idle'
    live = null
    emit('status', status())
    emit('history', history())
  }

  const final = (f: Fixture) => f.frames[f.frames.length - 1]!
  const commands: Partial<Record<Command, (args: Record<string, unknown>) => unknown>> = {
    get_config: () => config,
    web_role: () => params.has('hostSettings'),
    // One made-up extension, for the settings' extension tab.
    extensions: () => [
      {
        id: 'sample-ext',
        // What it shows is keys of its texts (manifest.json `locales`), in each of the app's languages.
        name: 'name',
        version: '0.1.1',
        description: 'description',
        source: 'C:\\Users\\player\\AppData\\Local\\net.lightouch.mmk\\extensions\\sample-ext.zip',
        ui: null,
        enabled: true,
        hooks: [
          { key: 'sample-ext/a1', kind: 'preprocessor', name: 'a1', description: 'a1.about' },
          { key: 'sample-ext/a2', kind: 'preprocessor', name: 'a2', description: '' },
          { key: 'sample-ext/m1', kind: 'middleware', name: 'm1', description: '' },
        ],
        error: null,
        locales: Object.fromEntries(
          Object.keys(TABLES).map((l) => [
            l,
            {
              name: `Sample Extension (${l})`,
              description: `Sample Extension: provides extra features for MMK (${l})`,
              a1: `Sample handler 1 (${l})`,
              'a1.about': `Sample handler for event 1 (${l})`,
              a2: `Sample handler 2 with a longer name (${l})`,
              m1: `Sample middleware (${l})`,
            },
          ]),
        ),
      },
    ],
    set_config: ({ changes }) => {
      config = { ...config, ...(changes as Partial<Config>) }
      return config
    },
    get_prefs: () => keptPrefs,
    get_barter: () => keptBarter,
    set_barter: ({ barter }) => {
      keptBarter = barter as BarterTrack
      emit('barter', barter)
    },
    set_prefs: ({ prefs }) => {
      keptPrefs = prefs as Prefs
    },
    status,
    profile: () => status().profile,
    fights: history,
    fight: ({ id }) =>
      id === liveId && live ? live : fights.has(id as number) ? final(fight(id as number)).view : null,
    // Whole, also when asked from a point on: the page takes a detail without `from` as it is (lib/detail.ts).
    fight_detail: ({ id }) => (fights.has(id as number) ? fight(id as number).detail : null),
    fight_hits: ({ id, who }) => {
      // By the player (the first of `who`): pets past the view's actors are not in the fixture's `who`.
      const ids = who as number[]
      const h = fight(id as number).hits.find((x) => ids.includes(x.who[0]!))
      if (!h) throw `測資沒有這些人的逐擊資料：${ids.join()}`
      return h.log
    },
    // The frame nearest before `at`.
    replay_view: ({ id, at }) => {
      const f = fight(id as number)
      const end = final(f).end
      const t = Math.min(Math.max(Number(at) || 0, 0), end)
      let fr = f.frames[0]!
      for (const x of f.frames) if (x.at <= t + 1e-9) fr = x
      return { view: fr.view, at: t, end }
    },
    replay_detail: ({ id }) => fight(id as number).detail,
    delete_fights: () => 0,
    export_fight: ({ id }) => `C:\\fixture\\mmk-${id}.json`,
    open_records_dir: () => {},
    dev_recordings: () => ({ dataDir: null, recordings: [] }),
    dev_replay: () => {},
    list_devices: () => [{ name: 'fixture', description: 'Fixture' }],
    detect_devices: () => [{ name: 'fixture', description: 'Fixture' }],
    ext_remove: () => {},
    ext_open_dir: () => {},
    open_captures_dir: () => {},
    has_captures: () => params.has('captures'),
    // `?standing`: our character stands 5 m from the first sample job's giver (NpcA).
    place_spots: () =>
      params.has('standing')
        ? { spots: { NpcA: { zone: 1, x: 3, y: 4, gate: false } }, at: { zone: 1, x: 0, y: 0 } }
        : { spots: {}, at: null },
    game_names: () => ({
      ...names,
      missions: SAMPLE_MISSIONS,
      barterShops: LOCAL_BARTER?.shops ?? SAMPLE_BARTER_SHOPS,
      ...SAMPLE_RECORD_NAMES,
      equipment: SAMPLE_EQUIPMENT_NAMES,
      equipmentIcons: SAMPLE_EQUIPMENT_ICONS,
      ...LOCAL_ALTERING?.names,
      ...LOCAL_NAMES,
      // `?unreadStart`: some rows' opening times were not read (GameData.unread_start_rows).
      ...(params.has('unreadStart') ? { unreadStartRows: { shop_product: 2, abyss_schedule: 1, some_new_kind: 3 } } : {}),
    }),
    // What the app's own rules make of the samples (src/dev/progress-now.json, `npm run fixture:rules`), moved from
    // when it was made to now. Not of the local copies (src/dev/local/): none is made of them.
    progress_now: () => {
      if (LOCAL_PROGRESS || LOCAL_BARTER || LOCAL_NAMES) {
        console.warn('progress_now: not made of src/dev/local/; the pages that use it show nothing')
        return null
      }
      const kind: SampleKind = params.has('sameName') ? 'sameName' : 'plain'
      return movedTo(PROGRESS_NOW[kind] as unknown as ProgressNow, Date.now() / 1000 - RULES_AT)
    },
    progress: () => {
      let p = LOCAL_PROGRESS ?? sampleProgress()
      if (params.has('sameName')) p = withSameName(p)
      const b = LOCAL_BARTER
      if (b) {
        p = {
          ...p,
          characters: p.characters.map((c) => ({
            ...c,
            dailyReset: b.dailyReset,
            weeklyReset: b.weeklyReset,
            records: c.records && { ...c.records, barter: b.purchases, inventory: b.inventory ?? c.records.inventory },
          })),
        }
      }
      const a = LOCAL_ALTERING
      if (a) {
        const by = Date.now() / 1000 - a.t
        const altering = {
          queues: a.altering.queues.map((q) => ({
            ...q,
            works: q.works.map((w) => ({ ...w, start: w.start + by, end: w.end + by })),
          })),
        }
        p = { ...p, characters: p.characters.map((c, i) => (i ? c : { ...c, records: c.records && { ...c.records, altering } })) }
      }
      return p
    },
    guild_chat: ({ q }) => {
      const c = q as ChatQuery
      const g = c.guild ?? '1'
      return queryChat(CHAT[g] ?? [], c, g)
    },
    guild_chat_guilds: () => LOCAL_CHAT?.guilds ?? sampleGuilds(),
    character: () => LOCAL_CHARACTER ?? sampleCharacter(),
    icons_ready: () => true,
    // Problems standing before the page started (kept files found not to read, ...); the e2e tests set them
    // (__fixtureProblems).
    problems: () => (window as unknown as { __fixtureProblems?: unknown[] }).__fixtureProblems ?? [],
    dye_unknown_icons: () => SAMPLE_DYE_UNKNOWN,
    region_info: () => ({ active: params.get('region') === 'jp' ? 'jp' : 'tw', setting: 'auto', running: [params.get('region') === 'jp' ? 'jp' : 'tw'] }),
    web_access: () => ({ running: false, error: null, urls: [] }),
    build_info: () => ({
      version: '0.0.0-fixture',
      // A viewer page older than its host (`?oldui`): the host was updated since the page was loaded.
      commit: params.has('oldui') ? '0000000' : UI_COMMIT,
      // It offers dev_recordings, as a dev build does.
      dev: true,
      core: { version: '1.0.0' },
    }),
    update_state: () => ({ latest: null, checked: true, checking: false, error: null }),
    check_update: () => ({ latest: null, checked: true, checking: false, error: null }),
    install_update: () => false,
    notifications: ({ device }) => {
      const d = devices.get(String(device))
      const l = sampleNotices(deviceLang(d?.lang, d?.browser ?? ''), Date.now() / 1000)
      return { ...l, items: [...sent, ...l.items] }
    },
    notify_device: ({ id, lang, browser }) => {
      devices.set(String(id), { lang: lang as Language, browser: String(browser ?? '') })
    },
    // The host's key (a made-up one: the e2e tests' browser has a fake push service), and the phones it sends to.
    push_key: () => 'BAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA',
    push_subscribe: ({ id, subscription }) => {
      pushed.set(String(id), subscription as Subscription)
    },
    push_unsubscribe: ({ id }) => {
      pushed.delete(String(id))
    },
    push_status: ({ id }) => ({ subscribed: pushed.has(String(id)), devices: pushed.size }),
    // What the page asked the host to send (__fixturePushTests): the e2e tests look at it.
    push_test: ({ id }) => {
      const w = window as unknown as { __fixturePushTests?: string[] }
      ;(w.__fixturePushTests ||= []).push(String(id))
    },
    // The window over the game: the page opened by itself (#/overlay/stage) shows what `notify` and other events bring.
    // A panel is up and listening once it asks (after it listens): the tests wait for this.
    overlay_take: () => {
      ;(window as unknown as { __overlayReady?: boolean }).__overlayReady = true
      return []
    },
    overlay_edit: () => {},
    // As the app: kept in the settings (the page set them already); what the tests look at.
    overlay_place: (a) => {
      const w = window as unknown as { __overlayPlaced?: unknown[] }
      ;(w.__overlayPlaced ||= []).push(a)
    },
    overlay_stage: () => ({ front: !params.has('gameBehind'), height: 0 }),
    overlay_hits: (a) => {
      ;(window as unknown as { __overlayHits?: unknown }).__overlayHits = a
    },
    overlay_idle: () => {},
    // As the app: shown, not kept.
    notify_try: ({ channels }) => {
      const [title, body] = TRY_WORDS[deviceLang(undefined, navigator.language)]
      const n: Notification = {
        id: 0,
        kind: 'altering',
        at: Date.now() / 1000,
        character: '',
        title,
        body,
        quiet: false,
        channels: channels as Channel[],
        failed: [],
      }
      ;(handlers.notify || []).forEach((h) => h(n))
      // `?notifyFails=push,…`: those channels are not reached.
      return (params.get('notifyFails') || '').split(',').filter((c) => (channels as Channel[]).includes(c as Channel))
    },
  }
  /** What each device said (notify_device). A notice comes as the app sends it: `__fixtureEmit('notify', …)`. */
  const devices = new Map<string, { lang: Language; browser: string }>()
  /** The phones subscribed to Web Push, by device id (push_subscribe). */
  const pushed = new Map<string, Subscription>()

  if (liveId !== null) setTimeout(play, 300)
  return {
    invoke: async <T>(cmd: Command, args?: Record<string, unknown>) => {
      const c = commands[cmd]
      if (!c) throw `fixture: no command ${cmd}`
      // For the UI's tests: a command made to fail, as the app's fails (an error string).
      if ((window as unknown as { __fixtureFail?: string[] }).__fixtureFail?.includes(cmd))
        throw `fixture: ${cmd} failed`
      return c(args || {}) as T
    },
    listen: async <T>(name: string, cb: (p: T) => void) => {
      ;(handlers[name] ||= []).push(cb as (p: unknown) => void)
      return () => {}
    },
    icon: (kind, name) => `${ICONS}${kind}/${name}.png`,
    // Pages of extensions are not played in the dev server.
    ext: (id, path) => `/ext/${id}/${path}`,
    readOnly: params.has('viewer'),
  }
}

/** `p` with every moment in it `by` seconds later (0 stays 0: not known). */
function movedTo(p: ProgressNow, by: number): ProgressNow {
  const at = (t: number) => (t > 0 ? t + by : t)
  const list = (l: ProgressNow['characters'][number]['daily']) => ({ ...l, reset: at(l.reset) })
  return {
    ...p,
    at: at(p.at),
    memberships: p.memberships?.map((m) => ({ ...m, start: at(m.start), expire: at(m.expire) })) ?? null,
    characters: p.characters.map((c) => ({
      ...c,
      daily: list(c.daily),
      weekly: list(c.weekly),
      quests: c.quests?.map((q) => ({ ...q, deadline: at(q.deadline) })) ?? null,
      arbeit: c.arbeit && {
        ...c.arbeit,
        next: at(c.arbeit.next),
        rows: c.arbeit.rows.map((j) => ({ ...j, deadline: at(j.deadline) })),
      },
      shops: c.shops.map((x) => ({ ...x, reset: at(x.reset) })),
    })),
  }
}
