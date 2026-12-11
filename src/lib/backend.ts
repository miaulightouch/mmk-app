// One seam to the Tauri backend, so the UI can also run in a plain browser against a stand-in (src/dev/fixture.ts).
import { convertFileSrc, invoke as tauriInvoke } from '@tauri-apps/api/core'
import type { Tail } from '@/lib/tail'
import type {
  ProgressNow,
  BarterTrack,
  BuildInfo,
  Character,
  ChatGuilds,
  ChatPage,
  ChatQuery,
  Command,
  Config,
  DeviceInfo,
  DevicePrefs,
  DevReplayInfo,
  FightSummary,
  ExtensionInfo,
  GameNames,
  HitLog,
  Language,
  NotifyList,
  Channel,
  Prefs,
  Progress,
  PushStatus,
  RegionInfo,
  ReplayFrame,
  Status,
  Subscription,
  TimelineDetail,
  UpdaterState,
  WebAccess,
  PlaceBook,
  StageView,
} from '@/types'

/** The panels over the game (src/overlay/). */
export type OverlayWidget = 'notice' | 'minimap' | 'meter' | 'altering'

export interface Backend {
  invoke<T>(cmd: Command, args?: Record<string, unknown>): Promise<T>
  listen<T>(event: string, cb: (payload: T) => void): Promise<() => void>
  /** URL of a cached game icon. */
  icon(kind: 'skill' | 'job' | 'abyss' | 'raid' | 'field' | 'item' | 'npc' | 'buff' | 'rune' | 'facility', name: string): string
  /** URL of a file of an extension's page (lib/extensions.ts). */
  ext(id: string, path: string): string
  /** Viewing only: no settings, no starting or stopping the capture. */
  readOnly?: boolean
}

const tauri: Backend = {
  invoke: (cmd, args) => tauriInvoke(cmd, args),
  // Events sent to this window (and those sent to all), not those meant for other windows. Loaded on first
  // use, so pages opened from other devices don't carry the window code.
  listen: async (event, cb) => {
    const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow')
    return getCurrentWebviewWindow().listen(event, (e) => cb(e.payload as never))
  },
  icon: (kind, name) => `${convertFileSrc('', 'icon')}${kind}/${name}.png`,
  ext: (id, path) => `${convertFileSrc('', 'ext')}${id}/${path}`,
}

let backend: Backend = tauri
export const inTauri = '__TAURI_INTERNALS__' in window
export function useBackend(b: Backend) {
  backend = b
}

/** The UI is a viewer (opened from another device). */
export const readOnly = () => backend.readOnly === true

export const extUrl = (id: string, path: string) => backend.ext(id, path)
let iconsVersion = ''
/** The icons now served are those of `GameNames.iconsVersion`. */
export function useIconsVersion(v: string) {
  iconsVersion = v
}
// Icons are kept a day: another client (the other service, or this one updated) may hold another image under the
// same name, so its URLs differ.
export const iconUrl = (kind: 'skill' | 'job' | 'abyss' | 'raid' | 'field' | 'item' | 'npc' | 'buff' | 'rune' | 'facility', name: string) => {
  const url = backend.icon(kind, name)
  return iconsVersion ? `${url}${url.includes('?') ? '&' : '?'}v=${encodeURIComponent(iconsVersion)}` : url
}
export const listen = <T>(event: string, cb: (payload: T) => void) => backend.listen<T>(event, cb)
const call = <T>(cmd: Command, args?: Record<string, unknown>) => backend.invoke<T>(cmd, args)

export const api = {
  getConfig: () => call<Config>('get_config'),
  /** The caller has the admin key (the app's own window always does). */
  webRole: () => call<boolean>('web_role'),
  /** Change the settings named in `changes` only (the others stay as the app has them); returns them as kept. The app
   * starts capture again itself when one it uses changed. */
  setConfig: (changes: Partial<Config>) => call<Config>('set_config', { changes }),
  /** The meter's display preferences; null until the UI first saves them. */
  getPrefs: () => call<Prefs | null>('get_prefs'),
  setPrefs: (prefs: Prefs) => call<void>('set_prefs', { prefs }),
  /** The barter page's list of the account in use; null until a device first saves it. */
  getBarter: () => call<BarterTrack | null>('get_barter'),
  /** The barter page's list, from any device. */
  setBarter: (barter: BarterTrack) => call<void>('set_barter', { barter }),
  status: () => call<Status>('status'),
  /** Which of the game's services MMK follows this run, and whose clients run. */
  regionInfo: () => call<RegionInfo>('region_info'),
  fights: () => call<FightSummary[]>('fights'),
  /** The live fight's carries the number of the last update it includes (see lib/tail.ts). */
  fight: (id: number) => call<Tail | null>('fight', { id }),
  /** With `from`, the live fight's detail from that point on only, for the actors in `have` (others
   * whole); see src/lib/detail.ts. */
  fightDetail: (id: number, from?: number, have?: number[]) =>
    call<TimelineDetail | null>('fight_detail', { id, from, have }),
  listDevices: () => call<DeviceInfo[]>('list_devices'),
  detectDevices: () => call<DeviceInfo[]>('detect_devices'),
  openCapturesDir: () => call<void>('open_captures_dir'),
  /** The recordings folder holds files. */
  hasCaptures: () => call<boolean>('has_captures'),
  gameNames: () => call<GameNames | null>('game_names'),
  placeSpots: () => call<PlaceBook>('place_spots'),
  iconsReady: () => call<boolean>('icons_ready'),
  /** The problems standing, for the status bar: kept files found not to read or open since MMK started, and those
   * told and not over yet (later ones come as `problem` and `problem-gone` events). */
  problems: () => call<{ where: string; message: unknown }[]>('problems'),
  /** Item icons drawn in grey with no dye though dyeable: their colours are not known. */
  dyeUnknownIcons: () => call<string[]>('dye_unknown_icons'),
  /** Our characters' daily and weekly missions as last heard (changes: `progress` events). */
  progress: () => call<Progress>('progress'),
  /** How our characters' progress stands now, by the game's rules (null until the game's names are read). */
  progressNow: () => call<ProgressNow | null>('progress_now'),
  /** Our character now (changes: `character` events). */
  character: () => call<Character>('character'),
  /** The guild channel's lines heard (new ones come as `guild-chat` events). */
  guildChat: (q: Partial<ChatQuery>) =>
    call<ChatPage>('guild_chat', { q: { region: null, guild: null, limit: null, before: null, search: null, fromMs: null, toMs: null, ...q } }),
  /** The guilds whose lines are kept, by game service. */
  guildChatGuilds: () => call<ChatGuilds>('guild_chat_guilds'),
  /** The notices sent and to come, in the language of this device (`device`: the id it keeps; new ones come as `notify` events). */
  notifications: (device: string) => call<NotifyList>('notifications', { device }),
  /** Tell the host this device's language (its setting, and its browser's) and what it does with notices. */
  notifyDevice: (id: string, lang: Language, browser: string, prefs: DevicePrefs) =>
    call<void>('notify_device', { id, lang, browser, prefs }),
  /** Show what a notice looks like where `channels` say (the settings' 試發): not kept. */
  /** Where it could not be delivered (none: it went everywhere asked). */
  notifyTry: (channels: Channel[]) => call<Channel[]>('notify_try', { channels }),
  /** A panel over the game (the app's own): what came before its part of the page listened. */
  overlayTake: (widget: OverlayWidget) => call<string[]>('overlay_take', { widget }),
  /** Show a panel to be placed: not pinned, with its handle. */
  overlayEdit: (widget: OverlayWidget) => call<void>('overlay_edit', { widget }),
  /** A panel was put here: its top left corner as fractions of the game's drawing area, which was `refH` pixels high. */
  overlayPlace: (widget: OverlayWidget, pinned: boolean, relX: number, relY: number, refH: number) =>
    call<void>('overlay_place', { widget, pinned, relX, relY, refH }),
  /** Whether the game is in front, as the panels' page starts (later: `stage` events). */
  overlayStage: () => call<StageView>('overlay_stage'),
  /** What of the panels' page takes the mouse ([x, y, width, height], css pixels), and whether a panel is being dragged. */
  overlayHits: (rects: Array<[number, number, number, number]>, hold: boolean) => call<void>('overlay_hits', { rects, hold }),
  /** The pinned notices' panel has nothing to show: the window goes if no other panel needs it. */
  overlayIdle: () => call<void>('overlay_idle'),
  /** The key this phone subscribes to Web Push against (the host's own). */
  pushKey: () => call<string>('push_key'),
  /** This phone's Web Push subscription, kept by the id of the device (the page's own: any viewer). */
  pushSubscribe: (id: string, subscription: Subscription) => call<void>('push_subscribe', { id, subscription }),
  pushUnsubscribe: (id: string) => call<void>('push_unsubscribe', { id }),
  /** Whether this device is subscribed, and how many devices are. */
  pushStatus: (id: string) => call<PushStatus>('push_status', { id }),
  /** A test message to this device, from the host (through the browser's push service, as a real notice goes). */
  pushTest: (id: string) => call<void>('push_test', { id }),
  /** The extensions found, loaded or not (none while they are off in the settings). */
  extensions: () => call<ExtensionInfo[]>('extensions'),
  /** Remove an extension's file or folder (the window only); takes effect at the next start. */
  extRemove: (id: string) => call<void>('ext_remove', { id }),
  extOpenDir: () => call<void>('ext_open_dir'),
  /** An extension's page asks its backend something (the app's window only). */
  extCall: (id: string, method: string, args?: unknown) =>
    call<unknown>('ext_call', { id, method, args: args ?? null }),
  webAccess: () => call<WebAccess>('web_access'),
  tailscaleInstalled: () => call<boolean>('tailscale_installed'),
  /** What the host runs: the app's build and its core (a viewer gets the host's). */
  buildInfo: () => call<BuildInfo>('build_info'),
  /** What the app's last look for an update found (it looks at start and every few hours; changes come as `update-state` events). */
  updateState: () => call<UpdaterState>('update_state'),
  /** Look for an update now. */
  checkUpdate: () => call<UpdaterState>('check_update'),
  /** Install the newer version and restart into it (progress: `update-progress` events). False: installed,
   * but it could not be started; MMK has to be opened again by hand. */
  installUpdate: () => call<boolean>('install_update'),
  /** Delete saved fights (never the live one); returns how many were. */
  deleteFights: (ids: number[]) => call<number>('delete_fights', { ids }),
  /** Save a fight as JSON in Downloads and show it there; returns the file's path. */
  exportFight: (id: number) => call<string>('export_fight', { id }),
  /** Open the folder the fights' record files (.mmkr) are in. */
  openRecordsDir: () => call<void>('open_records_dir'),
  /** A saved fight as it stood `at` seconds in, for playing it again in this viewer only (each keeps its own
   * clock; the live fight and other viewers are not affected). */
  replayView: (id: number, at: number) => call<ReplayFrame>('replay_view', { id, at }),
  /** A saved fight's per-skill timeline as it stood `at` seconds in. */
  replayDetail: (id: number, at: number) => call<TimelineDetail>('replay_detail', { id, at }),
  /** A saved fight's hits by `who` (a player and their pets), and the status effects on them and whom they hit. */
  fightHits: (id: number, who: number[]) => call<HitLog>('fight_hits', { id, who }),
  /** Dev builds only (the call fails in others): the recordings that can be replayed, newest first. */
  devRecordings: () => call<DevReplayInfo>('dev_recordings'),
  /** Dev builds only: play a recording at `speed` times its pace in place of capturing, or capture again (no path). */
  devReplay: (path: string | null, speed = 1) => call<void>('dev_replay', { path, speed }),
}
