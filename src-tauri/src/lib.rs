mod character;
mod chat;
mod commands;
mod config;
mod core_dl;
mod debugging;
mod dev;
// The raw material of the e2e test data, from saved fights (a test, run by hand: e2e_fixtures.rs).
#[cfg(all(test, feature = "fixture-gen"))]
mod e2e_fixtures;
mod engine;
mod ext;
mod extra_dl;
#[cfg(test)]
mod fixture_shape;
mod fs;
mod game;
mod gamewin;
mod history;
mod log;
mod map;
mod mmk_core;
mod msg;
mod notify;
mod notify_native;
mod overlay;
mod pcap;
mod places;
mod profile;
mod progress;
mod push;
mod rebuild;
mod region;
mod replay;
mod rules;
mod starter;
mod starts;
mod sysstat;
mod tailscale;
mod texts;
mod tracker;
mod tray;
#[cfg(test)]
mod types_ts;
mod update;
mod watchdog;
mod web;

use crate::msg::Msg;
use engine::{Engine, Source, Status};
use mmk_meter::view::{self, FightSummary};
use mmk_proto::v1::{self, request};
use parking_lot::Mutex;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};

pub use config::{BarterTrack, CloseAction, Config, Language, LimitBy, Prefs};
use dev::{data_dir, replay};

/// The WebView's arguments (`base`, from tauri.conf.json: drawn without the GPU), with the GPU let back
/// in when `gpu`.
fn browser_args(base: &str, gpu: bool) -> String {
    base.split_whitespace()
        .filter(|a| !(gpu && matches!(*a, "--disable-gpu" | "--disable-gpu-compositing")))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The main window, made here rather than from tauri.conf.json, for `browser_args`. Made again each time
/// it is shown from the tray (closing it destroys it); the window-state plugin puts it back where it was.
fn open_main_window(app: &AppHandle, gpu: bool) -> tauri::Result<()> {
    let mut wc = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == web::MAIN_WINDOW)
        .cloned()
        .expect("main window in tauri.conf.json");
    wc.additional_browser_args = Some(browser_args(
        wc.additional_browser_args.as_deref().unwrap_or_default(),
        gpu,
    ));
    wc.create = true;
    let n = web::window_opened(app);
    let w = match tauri::WebviewWindowBuilder::from_config(app, &wc).and_then(|b| b.build()) {
        Ok(w) => w,
        Err(e) => {
            web::window_closed(n);
            return Err(e);
        }
    };
    let handle = app.clone();
    w.on_window_event(move |e| {
        if let tauri::WindowEvent::Destroyed = e {
            web::window_closed(n);
            // Closing this window quits when the settings say so; closing any other (the panels over the game)
            // never does, even when it was the last one open (main window in the tray).
            if handle.state::<App>().config.lock().close_action == CloseAction::Exit {
                handle.exit(0);
            }
        }
    });
    Ok(())
}

/// Bring the window forward, making it again if it was closed.
fn show_main_window(app: &AppHandle) {
    // One at a time: two clicks in a row make one window.
    static SHOWING: Mutex<()> = Mutex::new(());
    let _one = SHOWING.lock();
    if let Some(w) = app.get_webview_window(web::MAIN_WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    // GPU use is read at start only: the window is made again as it was then.
    let gpu = app.state::<App>().gpu;
    if let Err(e) = open_main_window(app, gpu) {
        log::warn(format_args!("window: {e}"));
    }
}

struct App {
    engine: Engine,
    /// The game's service followed this run, and its folders (`region`).
    region: region::Dirs,
    /// `captures` in the data folder: where recordings go unless `Config::capture_dir` names another.
    default_captures_dir: PathBuf,
    /// The game client's data, once read ([`game`]).
    game: Arc<OnceLock<Arc<game::Game>>>,
    icons: Arc<AtomicBool>,
    /// The settings (`config.json`).
    config: config::KeptFile<Config>,
    /// How the meter is shown (`prefs.json`); None until the UI first saves them.
    prefs: config::KeptFile<Option<Prefs>>,
    /// The service followed last ("tw", "jp"; `last-region.json`): auto follows it while no client runs. Kept by MMK.
    last_region: config::KeptFile<String>,
    /// The barter shops the account in use follows (its profile's `barter.json`); None until a device first saves it
    /// (then a device may bring what it remembered), or while the account is not known.
    barter: Mutex<Option<BarterTrack>>,
    /// `gpu_acceleration` as it was at start.
    gpu: bool,
    /// Saved fights viewers are playing again.
    replays: replay::Replays,
    /// The folders of the extensions' pages, by id (ext.rs).
    ext_ui: std::collections::HashMap<String, PathBuf>,
    /// What the game's rules could not work out so far, logged once each (`rules::Drift`).
    drift: Mutex<rules::Drift>,
    /// Capture is started one start at a time (`start_capture`).
    starter: starter::Starter,
}

impl App {
    /// The folder recordings are saved to now.
    fn captures_dir(&self) -> PathBuf {
        self.config.lock().captures_dir(&self.default_captures_dir)
    }
}

fn save_config(app: &App) -> Result<(), Msg> {
    app.config.save()
}

/// The data folder (where `config.json` is).
pub(crate) fn data_folder(app: &App) -> &std::path::Path {
    app.config
        .path()
        .parent()
        .unwrap_or(std::path::Path::new("."))
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
struct DeviceInfo {
    name: String,
    description: String,
}

#[tauri::command]
fn list_devices() -> Result<Vec<DeviceInfo>, Msg> {
    let d = mmk_core::get()
        .ok_or_else(mmk_core::missing)?
        .devices(request::Kind::ListDevices(v1::ListDevices {}))?;
    Ok(d.into_iter()
        .map(|d| DeviceInfo {
            name: d.name,
            description: d.description,
        })
        .collect())
}

/// Physical adapters that see game traffic within ~2.5 s (the core probes them).
fn find_devices(port: u16) -> Result<Vec<v1::Device>, Msg> {
    mmk_core::get()
        .ok_or_else(mmk_core::missing)?
        .devices(request::Kind::DetectDevices(v1::DetectDevices {
            wait_ms: 2500,
            port: port as u32,
        }))
        .map_err(Msg::from)
}

/// Probe all physical adapters for ~2.5 s and return those carrying game traffic.
#[tauri::command]
async fn detect_devices(state: State<'_, App>) -> Result<Vec<DeviceInfo>, Msg> {
    let port = state.config.lock().port;
    let found = tauri::async_runtime::spawn_blocking(move || find_devices(port))
        .await
        .map_err(Msg::text)??;
    Ok(found
        .into_iter()
        .map(|d| DeviceInfo {
            name: d.name,
            description: d.description,
        })
        .collect())
}

/// Open the folder recordings are saved to.
#[tauri::command]
fn open_captures_dir(state: State<'_, App>) -> Result<(), Msg> {
    let dir = state.captures_dir();
    std::fs::create_dir_all(&dir).map_err(Msg::text)?;
    std::process::Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(Msg::text)?;
    Ok(())
}

/// The recordings folder holds files (kept by a dev build, or an earlier version): shown in all builds then, so they
/// can be found and deleted.
#[tauri::command]
fn has_captures(state: State<'_, App>) -> bool {
    crate::fs::read_dir("recordings", &state.captures_dir()).is_some_and(|mut d| d.next().is_some())
}

#[tauri::command]
fn get_config(state: State<'_, App>) -> Config {
    state.config.lock().clone()
}

#[tauri::command]
fn get_prefs(state: State<'_, App>) -> Option<Prefs> {
    state.prefs.lock().clone()
}

#[tauri::command]
fn get_barter(state: State<'_, App>) -> Option<BarterTrack> {
    state.barter.lock().clone()
}

/// Change the settings named in `changes` (as in the file: `{"idleSecs": 30}`), the others staying as they are now;
/// returns the settings as kept. Capture starts again when a setting it uses changed, or when it is not running.
#[tauri::command]
fn set_config(
    app: AppHandle,
    state: State<'_, App>,
    changes: serde_json::Map<String, serde_json::Value>,
) -> Result<Config, Msg> {
    change_config(&app, &state, &changes, false)
}

fn change_config(
    app: &AppHandle,
    state: &App,
    changes: &serde_json::Map<String, serde_json::Value>,
    remote: bool,
) -> Result<Config, Msg> {
    let (before, config) = {
        let mut c = state.config.lock();
        let before = c.clone();
        let mut next = before.with_changes(changes, remote)?;
        // Where the floating windows are and whether they are pinned are changed by the windows themselves
        // (overlay.rs), whatever a form loaded earlier sent.
        next.overlay.keep_placement_of(&before.overlay);
        if next.web_key.is_empty() {
            next.web_key = before.web_key.clone();
        }
        // Admin mode on: an admin key, unlike the view key (made when first turned on).
        if next.web_admin && (next.web_admin_key.is_empty() || next.web_admin_key == next.web_key) {
            next.web_admin_key = web::new_key();
        }
        *c = next.clone();
        (before, next)
    };
    // Failing to keep them, they still take effect this run (and the failure is told).
    let saved = save_config(state);
    state.engine.apply(&config, &state.default_captures_dir);
    web::apply(
        app,
        config.web_enabled,
        config.web_port,
        &config.web_key,
        config.admin_key(),
        config.web_tailscale,
    );
    overlay::apply(app);
    tray::refresh(app);
    // The other pages show the settings as they are now.
    web::emit(app, "config", ());
    saved?;
    let follow = region::resolve(
        &config.region,
        &state.last_region.lock().clone(),
        &region::running(),
    );
    // Another service: its fights and game data are opened at start.
    if follow != state.region.region {
        log::info(format_args!("service: {} set; starting again", follow));
        update::restart(app);
    } else {
        // The recording follows its settings without capture starting again (`Engine::apply`, above).
        let live = state.engine.status.lock().state == engine::State::Live;
        if !state
            .starter
            .after_save(before.restarts_capture(&config), live)
        {
            return Ok(config);
        }
        let a = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = start_live(a.clone()).await {
                log::warn(format_args!("capture: {e}"));
                a.state::<web::Standing>().tell(web::Problem {
                    r#where: START_LIVE.into(),
                    message: e,
                });
            }
        });
    }
    Ok(config)
}

/// A viewer may change the settings only with the admin key.
fn admin_only(args: &commands::Args) -> Result<(), commands::Refused> {
    if args.admin() {
        return Ok(());
    }
    Err(commands::Refused::Forbidden(Msg::key(
        "err.web.adminKeyNeeded",
    )))
}

/// `set_config` for a viewer: only the settings a viewer may change ([`config::Setting::remote`]); others refuse the
/// whole change.
fn set_config_remote(app: AppHandle, mut args: commands::Args) -> commands::Answer {
    admin_only(&args)?;
    let changes: serde_json::Map<String, serde_json::Value> = args.get("changes")?;
    let config = change_config(&app, &app.state::<App>(), &changes, true)
        .map_err(commands::Refused::Failed)?;
    commands::ok(config.for_viewer())
}

#[tauri::command]
fn set_prefs(app: AppHandle, state: State<'_, App>, prefs: Prefs) -> Result<(), Msg> {
    {
        let mut p = state.prefs.lock();
        if p.as_ref() == Some(&prefs) {
            return Ok(());
        }
        *p = Some(prefs.clone());
    }
    state.prefs.save()?;
    web::emit(&app, "prefs", prefs);
    Ok(())
}

/// The barter page's choices, changed from any device (a viewer too: it is a list on a page, not a setting of the PC).
#[tauri::command]
fn set_barter(
    app: AppHandle,
    state: State<'_, App>,
    found: State<'_, Arc<fs::Found>>,
    barter: BarterTrack,
) -> Result<(), Msg> {
    if state.barter.lock().as_ref() == Some(&barter) {
        return Ok(());
    }
    // Each account follows its own: kept in the profile in use, once it is known whose game it is.
    let dir = {
        let s = state.engine.store().lock();
        s.known().then(|| s.dir().to_path_buf())
    };
    let dir = dir.ok_or(Msg::key("err.config.accountUnknown"))?;
    let path = profile::barter(&dir);
    // One there that cannot be opened is not written over (one that does not read is set aside first).
    if !fs::load_json::<BarterTrack>("barter", &path, &found).writable() {
        return Err(Msg::key("err.barter.unreadable"));
    }
    let b = serde_json::to_vec_pretty(&barter).map_err(Msg::text)?;
    fs::write_atomic(&path, &b).map_err(Msg::text)?;
    *state.barter.lock() = Some(barter.clone());
    web::emit(&app, "barter", barter);
    Ok(())
}

/// The profile in use changed (profile.rs): its barter shops followed, fights and missions shown.
pub(crate) fn profile_changed(app: &AppHandle) {
    let (Some(st), Some(found)) = (app.try_state::<App>(), app.try_state::<Arc<fs::Found>>())
    else {
        return;
    };
    let (dir, info) = {
        let s = st.engine.store().lock();
        (s.known().then(|| s.dir().to_path_buf()), s.info())
    };
    if let Some(dir) = dir {
        let barter = match fs::load_json::<BarterTrack>("barter", &profile::barter(&dir), &found) {
            fs::Kept::Read(b) => Some(b),
            // Nothing kept, set aside, or not opened (logged; `set_barter` does not write over it).
            _ => None,
        };
        *st.barter.lock() = barter.clone();
        web::emit(app, "barter", barter.unwrap_or_default());
    }
    web::emit(app, "profile", info);
    let progress = st.engine.tracker.lock().progress.progress.clone();
    overlay::progress(app, &progress);
    web::emit(app, "progress", progress);
    web::emit(app, "history", fights(app.state()));
}

/// The profile in use.
#[tauri::command]
fn profile(state: State<'_, App>) -> profile::ProfileInfo {
    state.engine.store().lock().info()
}

/// The kind of problem a start of capturing that failed is told as (`change_config`); over once capture runs
/// (`start_capture`).
const START_LIVE: &str = "startLive";

/// Start capturing again (after the settings changed: `change_config`).
async fn start_live(app: AppHandle) -> Result<(), Msg> {
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || start_capture(&a))
        .await
        .map_err(Msg::text)?
        .map(|_| ())
}

/// Every start of capture: [`begin`] is private here, so nothing starts capture but through the starter.
mod capture {
    use super::*;

    /// [`begin`], one at a time ([`starter`]): asked while another start runs, it runs once more after that one if the
    /// settings capture uses changed meanwhile, else not at all. Ok(true): capture runs with the settings as they are.
    pub(crate) fn start_capture(app: &AppHandle) -> Result<bool, Msg> {
        let st = app.state::<App>();
        runs(app, st.starter.start(&st.engine, || begin(app)))
    }

    /// Stop capture and start it again from another source (`dev_replay`), through the starter like any start.
    #[cfg(feature = "dev")]
    pub(crate) fn restart_capture(app: &AppHandle) -> Result<bool, Msg> {
        let st = app.state::<App>();
        runs(app, st.starter.restart(&st.engine, || begin(app)))
    }

    /// What a start came to (`r`); Ok(true): capture runs, so a start that failed before ([`START_LIVE`]) is over.
    fn runs(app: &AppHandle, r: Result<bool, Msg>) -> Result<bool, Msg> {
        if matches!(r, Ok(true)) {
            app.state::<web::Standing>().over(START_LIVE);
        }
        r
    }

    /// Start capturing if the game runs (only through the starter: private to this module), detecting the adapter unless one was picked by hand.
    /// Ok(false): not started yet (no game, or no game traffic seen); worth retrying.
    fn begin(app: &AppHandle) -> Result<bool, Msg> {
        let st = app.state::<App>();
        let port = st.config.lock().port;
        #[cfg(feature = "dev")]
        if let Some((path, speed)) = replay() {
            st.engine
                .start(app.clone(), Source::Replay { path, speed }, port);
            return Ok(true);
        }
        #[cfg(not(feature = "dev"))]
        let _ = port;
        if mmk_core::get().is_none() {
            st.engine.wait_for_game(app, mmk_core::missing());
            return Ok(false);
        }
        let running = region::running();
        if !running.contains(&st.region.region) {
            let msg = match running.first() {
                None => Msg::key("status.waitingForGameStart"),
                Some(&"jp") => Msg::key("status.regionJpRunning"),
                Some(_) => Msg::key("status.regionTwRunning"),
            };
            st.engine.wait_for_game(app, msg);
            return Ok(false);
        }
        let mut c = st.config.lock().clone();
        if !(c.device_manual && c.device.is_some()) {
            st.engine
                .wait_for_game(app, Msg::key("status.detectingNic"));
            let Some(d) = find_devices(c.port)?.into_iter().next() else {
                return Ok(false);
            };
            let mut cfg = st.config.lock();
            if cfg.device_manual {
                return Ok(false);
            }
            (cfg.device, cfg.device_description) = (Some(d.name), Some(d.description));
            c = cfg.clone();
        }
        let device = c.device.clone().ok_or(Msg::key("err.capture.noNic"))?;
        let description = c
            .device_description
            .clone()
            .unwrap_or_else(|| device.clone());
        st.engine.start(
            app.clone(),
            Source::Live {
                device,
                description,
            },
            c.port,
        );
        Ok(true)
    }
}
#[cfg(feature = "dev")]
use capture::restart_capture;
use capture::start_capture;

#[tauri::command]
fn status(state: State<'_, App>) -> Status {
    state.engine.status.lock().clone()
}

#[tauri::command]
fn fights(state: State<'_, App>) -> Vec<FightSummary> {
    let live = view::summaries(&state.engine.tracker.lock().fights);
    state.engine.history().summaries(live)
}

/// A fight's whole view at the chart resolution; the live fight's carries the number of the last
/// update of `stream` it includes (see `web`).
fn fight_view(app: &AppHandle, id: u32, stream: web::Stream) -> Option<web::Update> {
    let st = app.state::<App>();
    let (step, chart) = st.engine.chart();
    {
        let tracker = st.engine.tracker.lock();
        if let Some(e) = tracker.fights.get(id) {
            let live = e.id == tracker.fights.current.id;
            return Some(web::whole(app, stream, live, || {
                view::meter_view(&tracker.fights, e, step, chart)
            }));
        }
    }
    let v = st.engine.history().load(id, step, chart)?;
    Some(web::whole(app, stream, false, || v))
}

#[tauri::command]
fn fight(app: AppHandle, id: u32) -> Option<web::Update> {
    fight_view(&app, id, web::Stream::Window)
}

/// Delete saved fights (not the live one); returns how many were.
#[tauri::command]
fn delete_fights(app: AppHandle, state: State<'_, App>, ids: Vec<u32>) -> usize {
    // The fight in progress is not deleted: it is saved again as it goes on.
    let ids: Vec<u32> = {
        let mut tracker = state.engine.tracker.lock();
        let current = tracker.fights.current.id;
        let ids: Vec<u32> = ids.into_iter().filter(|&i| i != current).collect();
        // This run's closed fights are listed (and shown) from memory first.
        tracker.fights.forget(&ids);
        ids
    };
    let n = state.engine.history().delete(&ids);
    state.replays.forget(&ids);
    if !ids.is_empty() {
        web::emit(&app, "history", fights(state));
    }
    n
}

/// Save a saved fight as plain JSON in the Downloads folder and show it there; returns the file's path.
#[tauri::command]
fn export_fight(app: AppHandle, state: State<'_, App>, id: u32) -> Result<String, Msg> {
    let json = state
        .engine
        .history()
        .export(id)
        .ok_or(Msg::key("err.fight.notFound"))?;
    let dir = app.path().download_dir().map_err(Msg::text)?;
    let start = state
        .engine
        .history()
        .summaries(vec![])
        .into_iter()
        .find(|s| s.id == id)
        .map_or(0.0, |s| s.start);
    let path = dir.join(format!("MMK-{}-{id}.json", engine::local_stamp(start)));
    std::fs::write(&path, json).map_err(Msg::text)?;
    if let Err(e) = std::process::Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn()
    {
        crate::log::warn(format_args!(
            "export: cannot show {} in Explorer: {e}",
            path.display()
        ));
    }
    Ok(path.display().to_string())
}

/// Open the folder the fights' record files are in.
#[tauri::command]
fn open_records_dir(state: State<'_, App>) -> Result<(), Msg> {
    let dir = state.engine.history().dir().to_path_buf();
    std::fs::create_dir_all(&dir).map_err(Msg::text)?;
    std::process::Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(Msg::text)?;
    Ok(())
}

/// A saved fight as it stood `at` seconds in, for a viewer playing it again (each keeps its own clock).
#[tauri::command]
fn replay_view(state: State<'_, App>, id: u32, at: f64) -> Result<replay::ReplayFrame, Msg> {
    let path = state
        .engine
        .history()
        .path(id)
        .ok_or(Msg::key("err.fight.notFound"))?;
    let (step, chart) = state.engine.chart();
    state
        .replays
        .view(id, &path, at, step, chart)
        .map_err(Msg::from)
}

/// A saved fight's per-skill damage over time as it stood `at` seconds in.
#[tauri::command]
fn replay_detail(
    state: State<'_, App>,
    id: u32,
    at: f64,
) -> Result<mmk_meter::view::TimelineDetail, Msg> {
    let path = state
        .engine
        .history()
        .path(id)
        .ok_or(Msg::key("err.fight.notFound"))?;
    let (step, _) = state.engine.chart();
    state.replays.detail(id, &path, at, step).map_err(Msg::from)
}
/// A saved fight's hits by `who` (a player and their pets), and the status effects on them and on whom they hit.
#[tauri::command]
async fn fight_hits(
    state: State<'_, App>,
    id: u32,
    who: Vec<u64>,
) -> Result<mmk_meter::hits::HitLog, Msg> {
    let path = state
        .engine
        .history()
        .path(id)
        .ok_or(Msg::key("err.fight.noHitData"))?;
    let who: std::collections::HashSet<u64> = who.into_iter().collect();
    // Hits are worked out once the game's tables are read.
    let game = state.game.get().cloned();
    tauri::async_runtime::spawn_blocking(move || {
        let p = history::playable(&path)?;
        mmk_meter::hits::hit_log(
            &p.snapshot,
            &p.events,
            p.idle,
            &who,
            game.as_ref().map(|g| &g.data),
        )
        .map_err(Msg::from)
    })
    .await
    .map_err(Msg::text)?
}

/// Per-skill damage over time of a fight, at the chart resolution.
#[tauri::command]
fn fight_detail(
    state: State<'_, App>,
    id: u32,
    from: Option<u32>,
    have: Option<Vec<u64>>,
) -> Option<view::TimelineDetail> {
    let (step, _) = state.engine.chart();
    {
        let tracker = state.engine.tracker.lock();
        if let Some(e) = tracker.fights.get(id) {
            let mut d = view::timeline_detail(&tracker.fights, e, step);
            drop(tracker);
            // The live fight changes only near its end: a receiver that has it sends where to start,
            // and whose detail it has.
            if let Some(from) = from {
                mmk_meter::view::cut_detail(&mut d, from, have.as_deref().unwrap_or_default());
            }
            return Some(d);
        }
    }
    state.engine.history().load_detail(id, step)
}

/// Our characters' daily and weekly missions as last told, the one told of last first.
#[tauri::command]
fn progress(state: State<'_, App>) -> progress::Progress {
    state.engine.tracker.lock().progress.progress.clone()
}

/// How our characters' progress stands now, by the game's rules (rules.rs): missions open and left, shops' stock
/// left, quests and jobs with their texts as the game shows them. None until the game's names are read.
#[tauri::command]
fn progress_now(state: State<'_, App>) -> Option<rules::ProgressNow> {
    let game = state.game.get()?.clone();
    let progress = state.engine.tracker.lock().progress.progress.clone();
    let now = rules::progress_now(&progress, &game.names, notify::unix_now());
    note_markers(&state, &now.unknown_markers);
    let new = state.drift.lock().new_missions(&now.unknown_missions);
    for key in new {
        log::warn(format_args!(
            "rules: mission {key} has no goal in the game data (not in it, or 0): shown as not known"
        ));
    }
    Some(now)
}

/// Logs the kinds of the game's markers left unknown in `unknown` not logged before this run.
fn note_markers(state: &App, unknown: &std::collections::BTreeMap<String, u32>) {
    let new = state.drift.lock().new_kinds(unknown);
    for (kind, n) in new {
        log::warn(format_args!(
            "rules: {n} of the game's markers of kind '{kind}' could not be filled in (a kind not known, or a word the game data lacks)"
        ));
    }
}

/// Our character now (see character.rs).
#[tauri::command]
fn character(state: State<'_, App>) -> character::Character {
    state.engine.tracker.lock().character.now.clone()
}

/// The guild channel's lines heard (see chat.rs): the newest that match, or the ones before `before`, of the
/// guild and game service asked for.
#[tauri::command]
fn guild_chat(
    state: State<'_, App>,
    found: State<'_, Arc<fs::Found>>,
    q: chat::ChatQuery,
) -> chat::ChatPage {
    let (active, root) = {
        let s = state.engine.store().lock();
        (s.region(), s.root().to_path_buf())
    };
    // Another service's: its newest profile's.
    match q.region.as_deref().filter(|r| *r != active) {
        Some(r) => profile::of_region(&root, r)
            .first()
            .map(|d| chat::ChatBook::load(d, &found).query(&q))
            .unwrap_or_default(),
        None => state.engine.tracker.lock().chat.query(&q),
    }
}

/// The guilds whose lines are kept, by game service.
#[tauri::command]
fn guild_chat_guilds(state: State<'_, App>, found: State<'_, Arc<fs::Found>>) -> chat::ChatGuilds {
    let (active, root) = {
        let s = state.engine.store().lock();
        (s.region(), s.root().to_path_buf())
    };
    chat::guilds_of(
        active,
        &state.engine.tracker.lock().chat,
        &region::REGIONS,
        |r| profile::of_region(&root, r).into_iter().next(),
        &found,
    )
}

/// Every notice to come, as things stand at `now`; None until the game's names are read (they say what a mission
/// takes, and name what is told of).
fn notice_plan(app: &AppHandle, now: f64) -> Option<Vec<notify::Planned>> {
    let st = app.state::<App>();
    let game = st.game.get()?.clone();
    let rules = st.config.lock().notify.clone();
    let barter = st.barter.lock().clone();
    let progress = st.engine.tracker.lock().progress.progress.clone();
    let plan = notify::plan(&progress, &game.names, barter.as_ref(), &rules, now);
    let mut unknown = std::collections::BTreeMap::new();
    for p in &plan {
        if let notify::Subject::Quest { title, .. } = &p.subject {
            rules::count_unknown(title, &mut unknown);
        }
    }
    note_markers(&st, &unknown);
    Some(plan)
}

/// The language notices go to `device` in (one that has not said what it is: the app's).
fn notice_language(app: &AppHandle, device: Option<&str>) -> Language {
    let st = app.state::<App>();
    let host = st.config.lock().language;
    let n = app.state::<notify::Notifier>();
    let s = n.store.lock();
    notify::language_of(
        device.and_then(|d| s.devices.get(d)),
        host,
        st.region.region,
    )
}

/// A notice (`notify::Notice` as JSON) as `device` shows it, as JSON.
pub(crate) fn notice_for(app: &AppHandle, device: Option<&str>, notice: &str) -> String {
    let n = match serde_json::from_str::<notify::Notice>(notice) {
        Ok(n) => n,
        Err(e) => {
            log::warn(format_args!("notice: not read: {e}"));
            return "null".into();
        }
    };
    serde_json::to_string(&n.shown(notice_language(app, device))).unwrap_or_else(|_| "null".into())
}

/// The notices sent and to come, in the language of `device` (the id it keeps; none: the app's).
#[tauri::command]
fn notifications(app: AppHandle, device: Option<String>) -> notify::NotifyList {
    let lang = notice_language(&app, device.as_deref());
    let now = notify::unix_now();
    let plan = notice_plan(&app, now).unwrap_or_default();
    app.state::<notify::Notifier>()
        .store
        .lock()
        .list(&plan, now, lang)
}

/// A device says what it is: its language setting, its browser's language, and what it does with notices (its own,
/// never the host's). Any viewer may: it is about that device alone.
#[tauri::command]
fn notify_device(
    app: AppHandle,
    id: String,
    lang: Language,
    browser: String,
    prefs: notify::DevicePrefs,
) -> Result<(), Msg> {
    let d = notify::Device {
        lang,
        browser,
        prefs,
        seen: 0.0,
    };
    if app
        .state::<notify::Notifier>()
        .device(&id, d, notify::unix_now())
    {
        Ok(())
    } else {
        Err(Msg::key("err.push.badDevice"))
    }
}

/// The key a phone subscribes against, to get Web Push (src/push.rs).
#[tauri::command]
fn push_key(app: AppHandle) -> String {
    app.state::<push::Push>().key()
}

/// A phone's subscription to Web Push, kept by the id of the device (as `notify_device`: about that device alone, so any
/// viewer may).
#[tauri::command]
fn push_subscribe(app: AppHandle, id: String, subscription: push::Subscription) -> Result<(), Msg> {
    if app
        .state::<push::Push>()
        .subscribe(&id, subscription, notify::unix_now())
    {
        Ok(())
    } else {
        Err(Msg::key("err.push.badSubscription"))
    }
}

#[tauri::command]
fn push_unsubscribe(app: AppHandle, id: String) {
    app.state::<push::Push>().unsubscribe(&id);
}

/// Whether device `id` is subscribed, and how many are.
#[tauri::command]
fn push_status(app: AppHandle, id: String) -> push::PushStatus {
    app.state::<push::Push>().status(&id)
}

/// A test message to device `id`, as it is subscribed.
#[tauri::command]
fn push_test(app: AppHandle, id: String) -> Result<(), Msg> {
    push::try_device(&app, &id)
}

/// Show what a notice looks like where `channels` say (from the settings: the host's, or a viewer with the admin key).
#[tauri::command]
fn notify_try(app: AppHandle, channels: Vec<notify::Channel>) -> Vec<notify::Channel> {
    app.state::<notify::Notifier>()
        .try_out(channels, notify::unix_now())
        .err()
        .unwrap_or_default()
}

/// Look for notices due every `notify::TICK`, from what is known then (so the plan is made again after a restart, from
/// what was kept), and send them.
fn watch_notices(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            let now = notify::unix_now();
            if let Some(plan) = notice_plan(&app, now) {
                let rules = app.state::<App>().config.lock().notify.clone();
                let quiet = rules.quiet.contains(engine::local_minute(now));
                app.state::<notify::Notifier>()
                    .tick(&plan, &rules, now, quiet);
            }
            std::thread::sleep(notify::TICK);
        }
    });
}

/// The item icons drawn with no dye though dyeable (their colours are not known), once icons can be loaded.
#[tauri::command]
fn dye_unknown_icons() -> Vec<String> {
    game::GAME_DIR
        .get()
        .map(|d| game::dye_unknown_icons(d))
        .unwrap_or_default()
}

/// The problems standing, for the status bar of a page that starts or comes back after they were told: kept files
/// found not to read or open since MMK started ([`fs::Found::told`]), and those told and not over yet
/// ([`web::Standing`]).
#[tauri::command]
fn problems(
    found: State<'_, Arc<fs::Found>>,
    standing: State<'_, web::Standing>,
) -> Vec<web::Problem> {
    standing.with_found(&found)
}

/// Whether skill and job icons can be loaded from icon://.
#[tauri::command]
fn icons_ready(state: State<'_, App>) -> bool {
    state.icons.load(Ordering::Relaxed)
}

/// Where other devices can open the meter.
#[tauri::command]
fn web_access(app: AppHandle) -> web::Access {
    web::access(&app)
}

/// Where the meter opens over https (on the tailnet), for a page opened over http to move to.
#[tauri::command]
fn web_https(app: AppHandle) -> Option<String> {
    web::https_origin(&app)
}

#[tauri::command]
fn web_role() -> bool {
    true
}

/// Tailscale is installed on this PC (its integration can be turned on).
#[tauri::command]
fn tailscale_installed() -> bool {
    tailscale::installed()
}

/// Where the NPCs who give part-time jobs and the moon gates they name stand: those the core ships with and those the
/// app has seen (places.rs). Asked for again as more are seen.
#[tauri::command]
fn place_spots(state: State<'_, App>) -> game::PlaceBook {
    let shipped = state
        .game
        .get()
        .map(|g| g.names.place_spots.clone())
        .unwrap_or_default();
    let t = state.engine.tracker.lock();
    let b = &t.character;
    let at = match (b.now.zone, b.at) {
        (Some(zone), Some((x, y))) => Some(game::Standing { zone, x, y }),
        _ => None,
    };
    game::PlaceBook {
        spots: b.places.merged(&shipped),
        at,
    }
}

/// Display names by table key, empty until read from the game client.
#[tauri::command]
fn game_names(state: State<'_, App>) -> Option<game::GameNames> {
    let (names, unknown) = rules::shown_names(state.game.get()?.names.clone());
    note_markers(&state, &unknown);
    Some(names)
}

commands::commands! {
    list_devices,
    detect_devices,
    // Nothing about this PC's adapters or the key.
    get_config => |app, args| commands::ok(get_config(app.state()).for_viewer()),
    // Only with the admin key (`Role::Admin`), and only the settings a viewer may change (`config::SETTINGS`).
    set_config => |app, args| set_config_remote(app, args),
    get_prefs => |app, args| commands::ok(get_prefs(app.state())),
    set_prefs,
    get_barter => |app, args| commands::ok(get_barter(app.state())),
    // The barter page's list: any viewer may change it.
    set_barter => |app, args| {
        set_barter(app.clone(), app.state(), app.state(), args.get("barter")?).map_err(commands::Refused::Failed)?;
        commands::ok(())
    },
    #[cfg(feature = "dev")]
    dev::dev_replay,
    #[cfg(feature = "dev")]
    dev::dev_recordings,
    status => |app, args| commands::ok(status(app.state())),
    profile => |app, args| commands::ok(profile(app.state())),
    region_info => |app, args| commands::ok(region_info(app.state())),
    fights => |app, args| commands::ok(fights(app.state())),
    fight => |app, args| commands::ok(fight_view(&app, args.get("id")?, web::Stream::Web)),
    fight_detail => |app, args| commands::ok(fight_detail(app.state(), args.get("id")?, args.get("from")?, args.get("have")?)),
    delete_fights,
    export_fight,
    open_records_dir,
    // A saved fight played again by this viewer alone (its own clock); nothing else changes.
    replay_view => |app, args| commands::found(replay_view(app.state(), args.get("id")?, args.get("at")?)),
    replay_detail => |app, args| commands::found(replay_detail(app.state(), args.get("id")?, args.get("at")?)),
    fight_hits => |app, args| commands::found(fight_hits(app.state(), args.get("id")?, args.get("who")?).await),
    game_names => |app, args| commands::ok(game_names(app.state())),
    place_spots => |app, args| commands::ok(place_spots(app.state())),
    icons_ready => |app, args| commands::ok(icons_ready(app.state())),
    // The problems standing (kept files found not to read or open, and those told and not over), for the status bar
    // of a page that starts or comes back later.
    problems => |app, _args| commands::ok(problems(app.state(), app.state())),
    dye_unknown_icons,
    progress => |app, args| commands::ok(progress(app.state())),
    progress_now => |app, args| commands::ok(progress_now(app.state())),
    character => |app, args| commands::ok(character(app.state())),
    guild_chat => |app, args| commands::ok(guild_chat(app.state(), app.state(), args.get("q")?)),
    guild_chat_guilds => |app, _args| commands::ok(guild_chat_guilds(app.state(), app.state())),
    notifications => |app, args| commands::ok(notifications(app, args.get("device")?)),
    // This device's own: any viewer.
    notify_device => |app, args| {
        notify_device(app, args.get("id")?, args.get("lang")?, args.get("browser")?, args.get("prefs")?).map_err(commands::Refused::Args)?;
        commands::ok(())
    },
    // A phone's own Web Push subscription: any viewer.
    push_key => |app, args| commands::ok(push_key(app)),
    push_subscribe => |app, args| {
        push_subscribe(app, args.get("id")?, args.get("subscription")?).map_err(commands::Refused::Args)?;
        commands::ok(())
    },
    push_unsubscribe => |app, args| {
        push_unsubscribe(app, args.get("id")?);
        commands::ok(())
    },
    push_status => |app, args| commands::ok(push_status(app, args.get("id")?)),
    push_test => |app, args| commands::ok(push_test(app, args.get("id")?).map_err(commands::Refused::Failed)?),
    // The floating windows are the host's own.
    overlay::overlay_take,
    overlay::overlay_edit,
    overlay::overlay_place,
    overlay::overlay_stage,
    overlay::overlay_hits,
    overlay::overlay_idle,
    notify_try => |app, args| {
        admin_only(&args)?;
        commands::ok(notify_try(app.clone(), args.get("channels")?))
    },
    ext::extensions => |app, args| commands::ok(ext::extensions(app.state())),
    ext::ext_call,
    // Removing an extension: the app's own window only.
    ext::ext_remove,
    // Opening the folder: the app's own window only.
    ext::ext_open_dir,
    open_captures_dir,
    has_captures,
    web_access,
    web_https => |app, args| commands::ok(web_https(app)),
    // Whether this caller has the admin key (the app's own window always does).
    web_role => |app, args| commands::ok(args.admin()),
    tailscale_installed,
    // For 關於, which a viewer shows too: what the host runs.
    build_info => |app, args| commands::ok(build_info()),
    update::check_update,
    update::update_state,
    update::install_update,
}

use config::GAME_EXE;

/// On auto, when only another service's client runs: remember it and start MMK again to follow it (each service
/// has its own fights and game data, opened at start). True when MMK is about to exit.
fn switch_region(app: &AppHandle) -> bool {
    let st = app.state::<App>();
    if region::known(&st.config.lock().region).is_some() {
        return false;
    }
    let running = region::running();
    let Some(&other) = running
        .first()
        .filter(|_| !running.contains(&st.region.region))
    else {
        return false;
    };
    log::info(format_args!(
        "service: the {other} client runs; starting again to follow it"
    ));
    *st.last_region.lock() = other.into();
    if let Err(e) = st.last_region.save() {
        log::warn(format_args!("last region: {e}"));
        return false;
    }
    update::restart(app)
}

/// The game's services: which one MMK follows, and which clients run.
#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
struct RegionInfo {
    /// The one followed this run ("tw", "jp").
    active: String,
    /// The setting it was chosen by ("auto", "tw", "jp").
    setting: String,
    /// The services whose client runs now.
    running: Vec<String>,
}

/// What this run is: the app's build and the core it loaded (for 關於, on the host and in a viewer).
#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
struct BuildInfo {
    /// The app's version (semver).
    version: String,
    /// The commit it was built from.
    commit: String,
    /// A build with the development features.
    dev: bool,
    /// The core in use; none while there is none.
    core: Option<CoreBuild>,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
struct CoreBuild {
    /// The core's own version (semver).
    version: String,
}

fn build_info_of(core: Option<&v1::CoreInfo>) -> BuildInfo {
    BuildInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        commit: COMMIT.into(),
        dev: cfg!(feature = "dev"),
        core: core.map(|i| CoreBuild {
            version: i.core_version.clone(),
        }),
    }
}

#[tauri::command]
fn build_info() -> BuildInfo {
    build_info_of(mmk_core::get().as_deref().map(|d| &d.info))
}

#[tauri::command]
fn region_info(state: State<'_, App>) -> RegionInfo {
    RegionInfo {
        active: state.region.region.into(),
        setting: state.config.lock().region.clone(),
        running: region::running().into_iter().map(String::from).collect(),
    }
}

/// Capture only while the game runs: start when it appears, stop when it exits. Until game traffic is
/// found, detection is retried every few seconds; after an error, when the game starts again (or when a setting
/// capture uses is saved, `change_config`). With `MMK_REPLAY`, the recording plays once instead.
fn watch_game(app: AppHandle) {
    dev::replay_from_env();
    std::thread::spawn(move || {
        let mut was = None;
        loop {
            if replay().is_some() {
                let st = app.state::<App>();
                if !st.engine.is_running() && st.engine.status.lock().state != engine::State::Error
                {
                    if let Err(e) = start_capture(&app) {
                        crate::log::error(format_args!("replay: cannot start: {e:?}"));
                    }
                }
                was = None;
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            let up = sysstat::process_running(GAME_EXE);
            let st = app.state::<App>();
            if up && switch_region(&app) {
                return;
            }
            let started = up && was == Some(false);
            if was != Some(up) {
                was = Some(up);
                if !up {
                    st.engine
                        .wait_for_game(&app, Msg::key("status.waitingForGameStart"));
                }
            }
            let failed = st.engine.status.lock().state == engine::State::Error;
            if up && (started || !failed) && !st.engine.is_running() {
                if let Err(e) = start_capture(&app) {
                    crate::log::warn(format_args!("capture: {e}"));
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// `MMK.exe --web on|off`: the remote view turned on or off in the MMK already running (handed to it by the
/// single-instance check), as the setting does, without showing its window. Lets another build take the port
/// for a while (testing another build on a phone) while this one keeps capturing.
fn web_arg(args: &[String]) -> Option<bool> {
    let i = args.iter().position(|a| a == "--web")?;
    match args.get(i + 1)?.as_str() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// `MMK.exe --quit`: the MMK already running quits, as from the tray's 結束 (the fight in progress is kept).
/// For replacing the exe with a new build.
fn quit_arg(args: &[String]) -> bool {
    args.iter().any(|a| a == "--quit")
}

fn set_web_enabled(app: &AppHandle, on: bool) {
    let st = app.state::<App>();
    let c = {
        let mut c = st.config.lock();
        c.web_enabled = on;
        c.clone()
    };
    web::apply(
        app,
        c.web_enabled,
        c.web_port,
        &c.web_key,
        c.admin_key(),
        c.web_tailscale,
    );
    if let Err(e) = save_config(&st) {
        log::warn(format_args!("config: {e}"));
    }
    tray::refresh(app);
    web::emit(app, "config", ());
    log::info(format_args!(
        "web: turned {} from the command line",
        if on { "on" } else { "off" }
    ));
}

/// What of the window is kept: where it was and how big.
/// The commit this was built from (build.rs).
pub(crate) const COMMIT: &str = env!("MMK_COMMIT");

const WINDOW_STATE: tauri_plugin_window_state::StateFlags =
    tauri_plugin_window_state::StateFlags::SIZE
        .union(tauri_plugin_window_state::StateFlags::POSITION)
        .union(tauri_plugin_window_state::StateFlags::MAXIMIZED);

/// What `--version` prints: one line of JSON.
fn version_line(version: &str, identifier: &str) -> String {
    serde_json::json!({ "version": version, "commit": COMMIT, "identifier": identifier, "dev": cfg!(feature = "dev") }).to_string()
}

pub fn run() {
    // `MMK.exe --rebuild …`: a history made again from captures, without a window; the MMK running goes on.
    if let Some(a) = rebuild::args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(match a {
            Ok(a) => rebuild::main(a),
            Err(e) => {
                eprintln!("--rebuild: {e}");
                2
            }
        });
    }
    let context = tauri::generate_context!();
    // `MMK.exe --version`: what this build is, for the scripts that put it in place, and nothing else.
    if std::env::args().any(|a| a == "--version") {
        // Not println!: that panics when whoever asked has already closed the pipe.
        use std::io::Write;
        let _ = writeln!(
            std::io::stdout(),
            "{}",
            version_line(
                &context.package_info().version.to_string(),
                &context.config().identifier
            )
        );
        return;
    }
    let debugging = debugging::guard();
    update::after_start();
    tauri::Builder::default()
        // One instance: a second one would capture and save the same fights again, and its WebView
        // would run inside the first one's processes. Starting it again brings the window forward.
        // When it was closed to the tray, the window is made again, outside the message handler the
        // plugin calls this from.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if quit_arg(&args) {
                log::info(format_args!("quitting: asked from the command line"));
                app.exit(0);
                return;
            }
            if let Some(on) = web_arg(&args) {
                set_web_enabled(app, on);
                return;
            }
            let app = app.clone();
            std::thread::spawn(move || show_main_window(&app));
        }))
        // Open where and as big as it was last closed.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(WINDOW_STATE)
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .register_uri_scheme_protocol("icon", |_, req| game::icon_response(req.uri().path()))
        .register_uri_scheme_protocol("ext", |ctx, req| {
            ext::response(ctx.app_handle(), req.uri().path())
        })
        .setup(move |app| {
            // `--web on|off` and `--quit` are for an MMK already running; with none, there is nothing to do.
            let args: Vec<String> = std::env::args().collect();
            if web_arg(&args).is_some() || quit_arg(&args) {
                std::process::exit(0);
            }
            let data_dir = data_dir(app.handle())?;
            log::init(&data_dir);
            let found = open_data(&data_dir);
            found.listen(app.handle());
            app.manage(found.clone());
            // Problems told from now on are kept for the pages that ask later, and told to those listening.
            let standing = web::Standing::default();
            standing.listen(app.handle());
            app.manage(standing);
            if let Some(line) = debugging::told(&debugging) {
                log::warn(format_args!("{line}"));
            }
            let kept_config =
                config::KeptFile::<Config>::load(data_dir.join("config.json"), "config", &found);
            let mut config = kept_config.lock().clone().clamped();
            let new_key = config.web_key.is_empty();
            if new_key {
                config.web_key = web::new_key();
            }
            app.manage(web::Hub::new());
            let web = (
                config.web_enabled,
                config.web_port,
                config.web_key.clone(),
                config.admin_key().to_string(),
                config.web_tailscale,
            );
            let game = Arc::new(OnceLock::new());
            let icons = Arc::new(AtomicBool::new(false));
            let cache_dir = dev::cache_dir(app.handle(), &data_dir);
            // The service followed this run: each keeps its own fights, world and game data.
            let running = region::running();
            let last_region = config::KeptFile::<String>::load(
                data_dir.join("last-region.json"),
                "last region",
                &found,
            );
            let last = last_region.lock().clone();
            let dirs = region::Dirs::new(
                region::resolve(&config.region, &last, &running),
                &data_dir,
                &cache_dir,
            );
            log::info(format_args!(
                "service {} (setting {}, running {running:?})",
                dirs.region, config.region
            ));
            let remember = last != dirs.region;
            if remember {
                *last_region.lock() = dirs.region.into();
            }
            let default_captures_dir = dirs.captures();
            // Each account's data apart (profile.rs): none known until the game tells whose it is.
            let store = profile::Store::open(
                dirs.profiles(),
                dirs.region,
                config.history_days,
                found.clone(),
            );
            let (host, ext_ui) = ext::load(
                &data_dir,
                &cache_dir,
                &config,
                &app.package_info().version.to_string(),
            );
            let engine = Engine::with_settings(store, &config, host, &default_captures_dir);
            let game_dir = game::GAME_DIR.get_or_init(|| dirs.game()).clone();
            // The core: kept or downloaded (core_dl.rs); the game data is read through it once it is there.
            {
                let (a, game, icons, tracker, r) = (
                    app.handle().clone(),
                    game.clone(),
                    icons.clone(),
                    engine.tracker.clone(),
                    dirs.region,
                );
                // First install of mmk-extra: turn the extensions on (read at start, so from the next one).
                let handle = app.handle().clone();
                extra_dl::start(data_dir.clone(), move || {
                    // The state is managed a moment after this runs; a first download is not that fast, but wait.
                    let st = loop {
                        if let Some(st) = handle.try_state::<App>() {
                            break st;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    };
                    st.config.lock().extensions = true;
                    if let Err(e) = save_config(&st) {
                        log::warn(format_args!("extra: could not save the settings: {e}"));
                    }
                });
                core_dl::start(data_dir.join("core"), move || {
                    game::load_game(
                        a.clone(),
                        game.clone(),
                        game_dir.clone(),
                        r,
                        icons.clone(),
                        tracker.clone(),
                    )
                });
            }
            let gpu = config.gpu_acceleration;
            let in_tray = config.start_in_tray;
            // Web Push's key and subscriptions, and the notices' list and devices, are the host's and the devices' (not a game
            // account's): the data folder itself.
            app.manage(push::Push::load(data_dir.join("push.json"), &found));
            app.manage(overlay::Overlay::default());
            app.manage(notify::Notifier::new(
                data_dir.join("notify.json"),
                vec![
                    Box::new(web::InApp(app.handle().clone())),
                    Box::new(notify_native::Native(app.handle().clone())),
                    Box::new(overlay::Notices(app.handle().clone())),
                    Box::new(push::WebPush(app.handle().clone())),
                ],
                &found,
            ));
            let st = App {
                engine,
                region: dirs,
                default_captures_dir,
                game,
                icons,
                config: {
                    *kept_config.lock() = config;
                    kept_config
                },
                prefs: config::KeptFile::load(data_dir.join("prefs.json"), "prefs", &found),
                last_region,
                // The account's, once it is known (`profile_changed`).
                barter: Mutex::new(None),
                gpu,
                replays: Default::default(),
                ext_ui,
                drift: Default::default(),
                starter: Default::default(),
            };
            app.manage(st);
            // The window's thread, which runs the windows, the tray and the commands that are not async, is watched:
            // stuck, the log says so with the locks held then, and a dump shows where every thread is.
            let (post, probe) = (app.handle().clone(), app.handle().clone());
            watchdog::main_thread(
                move |task| post.run_on_main_thread(task).is_ok(),
                move || {
                    let st = probe.state::<App>();
                    vec![
                        ("config", st.config.is_locked()),
                        ("tracker", st.engine.tracker.is_locked()),
                        ("extensions", st.engine.ext.is_locked()),
                        ("store", st.engine.store().is_locked()),
                        ("status", st.engine.status.is_locked()),
                    ]
                },
                data_dir.join("hangs"),
            );
            // Only now: requests from pages left open (the app restarting) use the state above.
            web::apply(app.handle(), web.0, web.1, &web.2, &web.3, web.4);
            tray::create(app.handle())?;
            if !in_tray {
                open_main_window(app.handle(), gpu)?;
            }
            if new_key {
                // A new key not kept changes on the next start: told in the log.
                if let Err(e) = save_config(&app.state::<App>()) {
                    log::error(format_args!("config: the new settings were not saved: {e}"));
                }
            }
            if remember && let Err(e) = app.state::<App>().last_region.save() {
                log::warn(format_args!("last region: not saved at start: {e}"));
            }
            watch_game(app.handle().clone());
            update::watch(app.handle().clone());
            watch_notices(app.handle().clone());
            overlay::apply(app.handle());
            Ok(())
        })
        // Also in: web.rs `call` (the read-only ones, for other devices), src/lib/backend.ts `api`, src/dev/mock.ts.
        .invoke_handler(invoke_handler())
        .build(context)
        .expect("error while running MMK")
        .run(|app, ev| match ev {
            // The last window was closed: keep running in the tray. That window may be the panels' (main window in
            // the tray, a notice closed), so closing the main window quits through its own handler
            // (open_main_window), as quitting from the tray or for an update does: with a code, and goes ahead.
            tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } => {
                api.prevent_exit();
                // Where the window was, kept should MMK not get to quit normally.
                use tauri_plugin_window_state::AppHandleExt;
                if let Err(e) = app.save_window_state(WINDOW_STATE) {
                    log::warn(format_args!("window state: {e}"));
                }
            }
            // Keep the fight in progress; let the extensions keep what they keep.
            tauri::RunEvent::Exit => {
                let st = app.state::<App>();
                st.engine.shutdown();
                *st.engine.ext.lock() = mmk_ext::host::Host::none();
            }
            _ => {}
        });
}

/// What this run keeps in `data_dir` is begun: kept files found not to read or open, from the first read on, are kept
/// in the `Found` returned (told to pages once it listens, and asked for by those that start later: `problems`),
/// and the start is noted for `--rebuild`, which tells by it whether the app started again between two captures.
fn open_data(data_dir: &std::path::Path) -> Arc<fs::Found> {
    let found = Arc::new(fs::Found::default());
    starts::record(data_dir, &found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every start of capture goes through the starter, so two never run at once: the game watch and a save each
    /// starting it was capture starting twice after every save. `begin` is private to the `capture` module (the
    /// compiler holds that); here: no file starts the engine but that module, with a source made anywhere else.
    #[test]
    fn capture_is_started_only_through_the_starter() {
        // The code of a file, comments, spaces and its tests left out (the tests name what is looked for).
        let code = |src: &str| -> String {
            let src = src.split("#[cfg(test)]\nmod tests {").next().unwrap_or(src);
            src.lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .flat_map(|l| l.chars().filter(|c| !c.is_whitespace()))
                .collect()
        };
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut files, mut dirs) = (Vec::new(), vec![dir.clone()]);
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    files.push(p);
                }
            }
        }
        assert!(files.len() > 20, "the sources: {}", dir.display());
        // `mod capture` in lib.rs: from its start to the `use` after it.
        let lib = code(include_str!("lib.rs"));
        let from = lib.find("modcapture{").expect("mod capture");
        let module = from..from + lib[from..].find("usecapture::").expect("use capture::");
        let (mut inside, mut outside) = (0, Vec::new());
        for f in &files {
            let name = f.strip_prefix(&dir).unwrap().to_string_lossy().to_string();
            // The engine itself takes the source; anywhere else, one is made (or the engine started) to start it.
            if name == "engine.rs" {
                continue;
            }
            let src = code(&std::fs::read_to_string(f).unwrap());
            for needle in ["engine.start(", "Source::Live{", "Source::Replay{"] {
                for (at, _) in src.match_indices(needle) {
                    if name == "lib.rs" && module.contains(&at) {
                        inside += 1;
                    } else {
                        outside.push((name.clone(), needle));
                    }
                }
            }
        }
        assert_eq!(outside, [], "capture started outside `mod capture`");
        // `engine.start(` and its source: the live one and the dev replay, in `begin`.
        assert_eq!(inside, 4);
    }

    /// Problems reach the pages only through `web::Standing`, so a page that starts or comes back is given those still
    /// standing (the `problems` command) and not those over; what it does is tested in web.rs, and here that each source
    /// is wired to it: a start of capturing that failed is told, and is over once capture runs (a start or a restart
    /// through the starter); progress.json's problem changes as the file does. Whatever tells or ends a problem
    /// by an event of its own (`emit` of `problem` / `problem-gone`), or drops one of these calls, fails here. The kept
    /// files found (fs.rs) are told by `fs::Found`, which the `problems` command gives as well.
    #[test]
    fn problems_are_told_and_ended_through_the_standing_ones() {
        let code = |src: &str| -> String {
            let src = src.split("#[cfg(test)]\nmod tests {").next().unwrap_or(src);
            src.lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .flat_map(|l| l.chars().filter(|c| !c.is_whitespace()))
                .collect()
        };
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut files, mut dirs) = (Vec::new(), vec![src.clone()]);
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    files.push(p);
                }
            }
        }
        for f in files {
            let name = f.strip_prefix(&src).unwrap().to_string_lossy().into_owned();
            if name == "web.rs" || name == "fs.rs" {
                continue;
            }
            let c = code(&std::fs::read_to_string(&f).unwrap());
            assert!(
                !c.contains("\"problem\"") && !c.contains("\"problem-gone\""),
                "{name} tells or ends a problem by an event of its own, not through web::Standing"
            );
        }
        let lib = code(include_str!("lib.rs"));
        let one = |needle: &str| assert_eq!(lib.matches(needle).count(), 1, "{needle}");
        // Kept and told from the start.
        one(
            "letstanding=web::Standing::default();standing.listen(app.handle());app.manage(standing);",
        );
        // A start that failed after the settings were saved.
        one("a.state::<web::Standing>().tell(web::Problem{r#where:START_LIVE.into(),message:e,});");
        // Over once capture runs, whichever way a start (or a restart) came to Ok(true).
        one(
            "fnruns(app:&AppHandle,r:Result<bool,Msg>)->Result<bool,Msg>{ifmatches!(r,Ok(true)){app.state::<web::Standing>().over(START_LIVE);}r}",
        );
        one("runs(app,st.starter.start(&st.engine,||begin(app)))");
        one("runs(app,st.starter.restart(&st.engine,||begin(app)))");
        one(".over(START_LIVE)");
        // The command a page asks with gives both.
        one("standing.with_found(&found)");
        let engine = code(include_str!("engine.rs"));
        assert_eq!(
            engine
                .matches(".state::<crate::web::Standing>().change(progress_problem.as_ref(),trouble.as_ref());progress_problem=trouble;")
                .count(),
            1
        );
    }

    /// Each start of the app is noted where `--rebuild` reads it.
    #[test]
    fn opening_the_data_folder_notes_the_start() {
        let dir = tempfile::tempdir().unwrap();
        open_data(dir.path());
        open_data(dir.path());
        assert_eq!(
            starts::read(&dir.path().join(starts::FILE))
                .unwrap()
                .at
                .len(),
            2
        );
    }

    #[test]
    fn the_build_says_its_core_version() {
        let none = build_info_of(None);
        assert_eq!(
            (none.version.as_str(), none.commit.as_str()),
            (env!("CARGO_PKG_VERSION"), COMMIT)
        );
        assert!(none.core.is_none());
        let info = v1::CoreInfo {
            core_version: "1.8.0".into(),
            major: 1,
            minor: 13,
            ..Default::default()
        };
        let d = build_info_of(Some(&info)).core.unwrap();
        assert_eq!(d.version, "1.8.0");
    }

    #[test]
    fn web_arg_reads_on_and_off_only() {
        let a = |v: &[&str]| web_arg(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(a(&["MMK.exe", "--web", "off"]), Some(false));
        assert_eq!(a(&["MMK.exe", "--web", "on"]), Some(true));
        assert_eq!(a(&["MMK.exe", "--web"]), None);
        assert_eq!(a(&["MMK.exe", "--web", "x"]), None);
        assert_eq!(a(&["MMK.exe"]), None);
    }

    #[test]
    fn quit_arg_is_the_flag_alone() {
        let a = |v: &[&str]| quit_arg(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(a(&["MMK.exe", "--quit"]));
        assert!(!a(&["MMK.exe"]));
        assert!(!a(&["MMK.exe", "--web", "off"]));
        let v: serde_json::Value =
            serde_json::from_str(&version_line("1.2.3", "net.lightouch.mmk")).unwrap();
        assert_eq!(
            (
                v["version"].as_str(),
                v["identifier"].as_str(),
                v["commit"].as_str()
            ),
            (Some("1.2.3"), Some("net.lightouch.mmk"), Some(COMMIT))
        );
    }

    /// A folder for one test, removed when it is dropped.
    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    /// The settings as this build writes them read back; any other shape (a value missing, of another type, or
    /// unknown) is set aside whole, not read in part (no settings from an older build are carried over: F24).
    #[test]
    fn settings_read_back_whole_and_another_shape_is_set_aside() {
        use crate::fs::Kept;
        let d = dir();
        let p = d.path().join("config.json");
        let mine = Config {
            chart_step: 0.1,
            web_enabled: true,
            close_action: CloseAction::Exit,
            ..Config::default()
        };
        std::fs::write(&p, serde_json::to_vec(&mine).unwrap()).unwrap();
        let Kept::Read(c) = fs::load_json::<Config>("config", &p, &crate::fs::Found::default())
        else {
            panic!("not read")
        };
        assert_eq!(
            serde_json::to_value(&c).unwrap(),
            serde_json::to_value(&mine).unwrap()
        );
        for other in [
            r#"{"chartStep": 0.1}"#.to_string(),
            serde_json::to_string(&mine)
                .unwrap()
                .replace(r#""closeAction":"exit""#, r#""closeAction":"minimize""#),
        ] {
            std::fs::write(&p, &other).unwrap();
            assert!(
                matches!(
                    fs::load_json::<Config>("config", &p, &crate::fs::Found::default()),
                    Kept::SetAside(_)
                ),
                "{other}"
            );
            assert!(!p.exists());
            std::fs::remove_file(d.path().join("config.json.bad")).unwrap();
        }
    }

    #[test]
    fn the_webview_uses_the_gpu_only_when_asked() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let w = &conf["app"]["windows"][0];
        assert_eq!(w["create"], false, "made in setup (open_main_window)");
        let base = w["additionalBrowserArgs"].as_str().unwrap();
        assert!(!Config::default().gpu_acceleration);
        assert_eq!(browser_args(base, false), base);
        let on = browser_args(base, true);
        assert!(!on.contains("gpu"), "{on}");
        assert!(on.contains("--disable-features=msWebOOUI"), "{on}");
    }

    #[test]
    fn closing_the_window_keeps_mmk_in_the_tray_unless_set_otherwise() {
        let c = Config::default();
        assert_eq!(c.close_action, CloseAction::Tray);
        assert!(!c.start_in_tray);
    }

    #[test]
    fn recordings_go_to_an_absolute_folder_only() {
        let c = |d: &str| {
            Config {
                capture_dir: d.into(),
                ..Config::default()
            }
            .clamped()
            .capture_dir
        };
        assert_eq!(c(""), "");
        assert_eq!(c("captures"), "", "relative");
        let abs = std::env::temp_dir()
            .join("mmk-captures")
            .display()
            .to_string();
        assert_eq!(c(&format!("  {abs} ")), abs);
        assert_eq!(Config::default().capture_dir, "");
    }

    #[test]
    fn an_unreadable_file_is_set_aside() {
        let tmp = dir();
        let d = tmp.path().to_path_buf();
        let p = d.join("config.json");
        std::fs::write(&p, b"{\"chartStep\": 0.").unwrap();
        assert!(matches!(
            fs::load_json::<Config>("config", &p, &crate::fs::Found::default()),
            crate::fs::Kept::SetAside(_)
        ));
        assert_eq!(
            std::fs::read(d.join("config.json.bad")).unwrap(),
            b"{\"chartStep\": 0."
        );
        assert!(matches!(
            fs::load_json::<Config>("config", &d.join("none.json"), &crate::fs::Found::default()),
            crate::fs::Kept::Missing
        ));
    }
}
