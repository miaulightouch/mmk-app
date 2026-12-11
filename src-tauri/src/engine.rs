//! Capture/decode thread and the views it pushes to the UI.
//!
//! Latency/overhead design:
//! - Npcap runs in immediate mode with a kernel BPF filter on the server source port, so only
//!   the packets we decode are copied to user space, the moment they arrive.
//! - Decoding happens on the capture thread (no queues); only messages we use are decompressed.
//! - The UI gets an event only when numbers changed, so idle costs nothing; with `throttle` on,
//!   at most every `EMIT_MIN`, so a burst of hits is coalesced into one repaint.

use crate::mmk_core::{self, Core, Requests};
use crate::msg::Msg;
use crate::pcap::{self as pcapfile, LINKTYPE_ETHERNET};
use mmk_meter::view::{meter_view, summaries, unix_now};
use mmk_proto::Message;
use mmk_proto::v1::{self, request};
use parking_lot::Mutex;
use serde::Serialize;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

use crate::history::History;
use crate::profile::Store;
use crate::sysstat::{Sampler, Usage};
use crate::tracker::{Extensions, News, Tracker};

/// Minimum spacing of meter events (10 Hz). Each is a snapshot of the fight (mostly the end of its
/// timelines, see `web`), so this bounds the work and garbage of the UI as well as how often it repaints.
const EMIT_MIN: Duration = Duration::from_millis(100);
const STATUS_EVERY: Duration = Duration::from_secs(1);

/// Finished fights kept in memory; older ones are read back from disk (`History`) when asked for.
const KEEP_IN_MEMORY: usize = 4;

/// Where packets come from.
#[derive(Clone, Debug)]
pub enum Source {
    /// A network adapter; the raw packets are also saved as a .pcap while the settings say so ([`recording_of`]).
    Live { device: String, description: String },
    /// A recording played at `speed` times its pace, as if live (`MMK_REPLAY`, for measuring and
    /// testing; dev builds only, see the `dev` feature). A folder plays its recordings one after
    /// another, waiting at most `MAX_GAP_SECS` between them.
    #[cfg(feature = "dev")]
    Replay { path: PathBuf, speed: f64 },
}

/// Where live captures are saved, and how many are kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub dir: PathBuf,
    pub keep: Keep,
}

/// Recordings to keep: those newer than N days, or the newest N files.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Keep {
    Days(u32),
    Count(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(rename = "EngineState"))]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Idle,
    /// Waiting for the game, or for its traffic.
    Waiting,
    Live,
    Error,
}

/// Something that is wrong while capturing goes on, and that the bar shows until it stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(rename = "WarningKind"))]
#[serde(rename_all = "lowercase")]
pub enum WarnKind {
    /// The packets are not being saved to a recording (it could not be opened, or writing failed): history cannot be
    /// rebuilt from what is not recorded.
    Recording,
    /// The capture loop has not run for a while (stuck: a lock, a slow disk).
    Stalled,
    /// Some of the core's messages could not be read (a changed game, a damaged stream).
    Unreadable,
    /// Kinds of message the core reads look moved by a game update (`Status.drifted_kinds`): the core needs one.
    Drifted,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(rename = "Warning"))]
#[serde(rename_all = "camelCase")]
pub struct Warn {
    pub kind: WarnKind,
    /// What the system or the core said, or the numbers (shown as it is).
    pub detail: String,
}

/// Put `kind` in `warnings` with `detail` (replacing the one of its kind), or take it out (`None`).
pub(crate) fn set_warning(warnings: &mut Vec<Warn>, kind: WarnKind, detail: Option<String>) {
    warnings.retain(|w| w.kind != kind);
    if let Some(detail) = detail {
        warnings.push(Warn { kind, detail });
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: State,
    pub source: Msg,
    pub error: Option<Msg>,
    pub packets: u64,
    pub frames: u64,
    pub messages: u64,
    pub flows: usize,
    /// Packets the capture driver dropped, and stream holes skipped.
    pub dropped: u64,
    pub gaps: u64,
    /// Messages of the game the core could not read.
    pub unreadable: u64,
    /// Times the core started over after a fault of its own (`CoreReset`) since capturing began: who is who is known
    /// again only from each of them on.
    pub core_resets: u64,
    /// What is wrong, if anything (see [`WarnKind`]).
    pub warnings: Vec<Warn>,
    /// Capture→decode latency over the last second, ms.
    pub latency_avg_ms: f64,
    pub latency_max_ms: f64,
    /// A fight is going on: the current one has hits, the last within the idle time that ends it.
    pub in_combat: bool,
    /// The profile in use (profile.rs).
    pub profile: crate::profile::ProfileInfo,
    /// The game's traffic is read, and whose game it is is not known: what is made waits to be put in its place.
    pub unidentified: bool,

    pub usage: Usage,
}

pub struct Engine {
    pub tracker: Arc<Mutex<Tracker>>,
    /// The extensions, behind their own lock (tracker.rs [`Extensions`]): never taken while holding the tracker's.
    pub ext: Extensions,
    /// The profiles, and the one in use: its fights saved to disk (each when it closes and when capture stops), world,
    /// missions and guild lines. Locked after the tracker.
    store: Arc<Mutex<Store>>,
    /// Space meter events at least `EMIT_MIN` apart; read on every event, so it applies at once.
    pub throttle: Arc<AtomicBool>,
    /// Chart resolution, ms per timeline entry.
    pub step_ms: Arc<AtomicU32>,
    /// How many of the top actors the live chart draws (Config::chart_actors).
    pub chart_actors: Arc<AtomicU32>,
    running: Mutex<Option<(Arc<AtomicBool>, JoinHandle<()>)>>,
    pub status: Arc<Mutex<Status>>,
    /// Who-is-who kept from the last run, until the core has it.
    resume: Arc<Mutex<Option<v1::Resume>>>,
    /// The recording asked for ([`Engine::apply`]); the capture running follows it ([`Recorder`]).
    recording: Arc<Mutex<Wanted>>,
}

/// The recording asked for, and how many times that changed (the capture loop follows it when it did).
#[derive(Default)]
struct Wanted {
    generation: u64,
    recording: Option<Recording>,
}

impl Wanted {
    /// Ask for `r` (`None`: no recording); true if that changed what was asked.
    fn set(&mut self, r: Option<Recording>) -> bool {
        if self.recording == r {
            return false;
        }
        self.recording = r;
        self.generation += 1;
        true
    }
}

/// Raw packets are recorded by dev builds only (the `dev` feature).
const RECORDS: bool = cfg!(feature = "dev");

/// Where live packets are recorded with the settings `c` (`None`: not recorded); `default_dir`: the data folder's
/// `captures`, used when the settings name no folder.
pub(crate) fn recording_of(c: &crate::config::Config, default_dir: &Path) -> Option<Recording> {
    (RECORDS && c.save_captures).then(|| Recording {
        dir: c.captures_dir(default_dir),
        keep: c.keep(),
    })
}

/// Where packets are written: the .pcap ([`pcapfile::Writer`]; a buffer in tests).
trait Sink {
    fn write(&mut self, ts: f64, data: &[u8]) -> std::io::Result<()>;
    fn flush(&mut self) -> std::io::Result<()>;
}

impl<W: std::io::Write> Sink for pcapfile::Writer<W> {
    fn write(&mut self, ts: f64, data: &[u8]) -> std::io::Result<()> {
        pcapfile::Writer::write(self, ts, data)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        pcapfile::Writer::flush(self)
    }
}

/// The recording a live capture writes, following the one asked for ([`Wanted`]) while capture goes on.
struct Recorder<W> {
    wanted: Arc<Mutex<Wanted>>,
    /// The generation of [`Wanted`] followed last (`None`: not yet).
    seen: Option<u64>,
    /// The recording `out` was opened for.
    asked: Option<Recording>,
    out: Option<W>,
}

/// What [`Recorder::follow`] did.
#[derive(Debug, PartialEq)]
enum Followed {
    /// The same recording goes on (at most, older recordings beyond a new limit were deleted).
    Same,
    /// The one open (if any) ended and the one asked for (if any) was opened; what failed doing it (`flush` of the
    /// one ended, `open` of the new one), with why.
    Switched(Vec<(&'static str, String)>),
}

impl<W: Sink> Recorder<W> {
    fn new(wanted: Arc<Mutex<Wanted>>) -> Self {
        Self {
            wanted,
            seen: None,
            asked: None,
            out: None,
        }
    }

    /// Follow the recording asked for, if that changed since last time: a recording asked in another folder, or
    /// asked for or no more, ends the one open and opens the new one (`open`), and `set_tap` is told whether one is
    /// open now (the core hands over raw packets only then). Only how many to keep changed: the recording goes on
    /// in the same file, older ones beyond the new limit deleted (`prune`); a new file would start mid-fight, and
    /// a fight split across two files may rebuild slightly differently from one recorded in one.
    fn follow(
        &mut self,
        open: impl FnOnce(&Recording) -> Result<W, String>,
        prune: impl FnOnce(&Recording),
        set_tap: impl FnOnce(bool),
    ) -> Followed {
        let (generation, want) = {
            let w = self.wanted.lock();
            (w.generation, w.recording.clone())
        };
        if self.seen == Some(generation) {
            return Followed::Same;
        }
        self.seen = Some(generation);
        if let (Some(was), Some(now), Some(_)) = (&self.asked, &want, &self.out)
            && was.dir == now.dir
        {
            if was.keep != now.keep {
                prune(now);
            }
            self.asked = want;
            return Followed::Same;
        }
        let mut failed = Vec::new();
        if let Some(mut w) = self.out.take()
            && let Err(e) = w.flush()
        {
            failed.push(("flush", e.to_string()));
        }
        self.out = want
            .as_ref()
            .and_then(|r| open(r).map_err(|e| failed.push(("open", e))).ok());
        self.asked = want;
        set_tap(self.out.is_some());
        Followed::Switched(failed)
    }

    /// Write `packets` (stamp, bytes) to the recording open, if any; it ends at the first that fails.
    fn write<'a>(
        &mut self,
        packets: impl IntoIterator<Item = (f64, &'a [u8])>,
    ) -> Result<(), String> {
        let Some(w) = &mut self.out else {
            return Ok(());
        };
        let r = packets
            .into_iter()
            .try_for_each(|(ts, data)| w.write(ts, data))
            .map_err(|e| e.to_string());
        if r.is_err() {
            self.out = None;
        }
        r
    }

    /// Flush the recording open, if any; it ends if that fails.
    fn flush(&mut self) -> Result<(), String> {
        let Some(w) = &mut self.out else {
            return Ok(());
        };
        let r = w.flush().map_err(|e| e.to_string());
        if r.is_err() {
            self.out = None;
        }
        r
    }

    #[cfg(test)]
    fn is_open(&self) -> bool {
        self.out.is_some()
    }
}

/// Open the recording `r` of a live capture (a new .pcap, older ones beyond its limit deleted).
fn open_live(r: &Recording) -> Result<pcapfile::Writer<BufWriter<File>>, String> {
    open_recording(r, LINKTYPE_ETHERNET)
}

/// Delete recordings beyond the limit of `r`, now.
fn prune_now(r: &Recording) {
    prune(&r.dir, r.keep, SystemTime::now())
}

/// Tell the core whether to hand over raw packets (`options`, from [`Tracker::options`]).
fn set_tap(dec: &impl Requests, options: v1::SetOptions) {
    if let Err(e) = dec.ask(request::Kind::SetOptions(options)) {
        crate::log::warn(format_args!("core: options: {e}"));
    }
}

/// Have the core capture on `device`: first the recording asked for opens ([`Recorder::follow`]) and the core is
/// told whether to hand over raw packets (`options`), so a recording has the capture's packets from the first. What
/// the recording did, and whether the capture started.
fn start_live<W: Sink>(
    dec: &impl Requests,
    rec: &mut Recorder<W>,
    open: impl FnOnce(&Recording) -> Result<W, String>,
    prune: impl FnOnce(&Recording),
    options: impl FnOnce(bool) -> v1::SetOptions,
    device: &str,
    port: u16,
) -> (Followed, Result<(), String>) {
    let followed = rec.follow(open, prune, |tap| set_tap(dec, options(tap)));
    let started = dec.ask(request::Kind::StartCapture(v1::StartCapture {
        device: device.to_string(),
        port: port as u32,
    }));
    (followed, started)
}

/// What the recording [`Followed`] changed in `status`: when it switched, the status to show.
fn followed_status(status: &Mutex<Status>, followed: Followed) -> Option<Status> {
    let Followed::Switched(failed) = followed else {
        return None;
    };
    let mut s = status.lock();
    recording_switched(&mut s, &failed);
    Some(s.clone())
}

/// What the recording did ([`followed_status`]) shown: the status after a switch sent to the pages; the same
/// recording going on sends nothing.
fn show_followed<R: tauri::Runtime>(
    app: &AppHandle<R>,
    status: &Mutex<Status>,
    followed: Followed,
) {
    if let Some(s) = followed_status(status, followed) {
        crate::web::emit(app, "status", s);
    }
}

/// The recording switched ([`Followed::Switched`]) with `failed`: each failure logged, and the status bar's recording
/// warning set or taken off ([`warning_after`]).
fn recording_switched(s: &mut Status, failed: &[(&'static str, String)]) {
    for (what, e) in failed {
        crate::log::error(format_args!(
            "recording: {what} failed, packets are not being saved: {e}"
        ));
    }
    set_warning(&mut s.warnings, WarnKind::Recording, warning_after(failed));
}

/// The recording's warning once it switched (`failed`: what failed doing it, [`Followed::Switched`]): the new one
/// not opening; a flush of the one ended that failed is only logged, as that one is over.
fn warning_after(failed: &[(&'static str, String)]) -> Option<String> {
    failed
        .iter()
        .find(|(what, _)| *what == "open")
        .map(|(_, e)| e.clone())
}

/// Older saved worlds are not resumed.
pub(crate) const WORLD_MAX_AGE: Duration = Duration::from_secs(12 * 3600);

/// What the last run left of who is who, to take over: the newest world of the service (while it is recent
/// enough). A run that did not know whose game it was leaves one without the account (the unknown profile, or the
/// one waiting): the connection it carries goes on in this run, and no message of the game will tell whose it is
/// until the player changes zone, so the account is taken from an account profile's world that has it and has a
/// connection in common (the same connection is the same player; the core applies it only once that connection is
/// seen again, `try_resume`).
fn resume_of(root: &Path, region: &str, found: &crate::fs::Found) -> Option<v1::Resume> {
    let recent = |t: &SystemTime| t.elapsed().is_ok_and(|a| a < WORLD_MAX_AGE);
    // One that does not read is set aside (logged): this run's world takes its place.
    let read = |p: &Path| crate::fs::load_with("world", p, found, |b| v1::Resume::decode(b)).read();
    let worlds = crate::profile::worlds(root, region);
    let (first, rest) = worlds.split_first().filter(|(f, _)| recent(&f.0))?;
    let mut resume = read(&first.1)?;
    if resume.self_identity.is_none() {
        resume.self_identity = rest
            .iter()
            .filter(|(t, p)| recent(t) && p.parent().is_some_and(crate::profile::is_account))
            .filter_map(|(_, p)| read(p))
            .find(|w| w.self_identity.is_some() && w.flows.iter().any(|f| resume.flows.contains(f)))
            .and_then(|w| w.self_identity);
    }
    Some(resume)
}

/// Drop the fights older than `days` from `history` (deleting their files, writing its index) on a thread of its own:
/// [`Engine::apply`] runs on the main thread (saving the settings), which must not wait for the disk, and with
/// nothing locked.
fn prune_fights(history: Arc<History>, days: u32) {
    let spawned = std::thread::Builder::new()
        .name("mmk-prune".into())
        .spawn(move || history.set_keep_days(days));
    if let Err(e) = spawned {
        crate::log::warn(format_args!("history: no thread to drop old fights: {e}"));
    }
}

/// [`save_world`] in the profile in use: the store is locked only to know where, not while the disk writes. Live,
/// the capture thread, which calls this, is the one that moves to another profile (`profile::follow`), so the
/// folder is still the one in use.
fn keep_world(store: &Mutex<Store>, w: &v1::Resume) {
    let path = store.lock().world();
    save_world(&path, w);
}

#[cfg(test)]
thread_local! {
    /// Called as [`save_world`] starts writing (tests: what is locked then).
    static WRITING_WORLD: std::cell::RefCell<Option<Box<dyn Fn()>>> = Default::default();
}

/// Write `w` to `path` whole or not at all: a run killed while writing leaves the one before.
fn save_world(path: &std::path::Path, w: &v1::Resume) {
    #[cfg(test)]
    WRITING_WORLD.with(|f| {
        if let Some(f) = &*f.borrow() {
            f()
        }
    });
    if let Err(e) = crate::fs::write_atomic(path, &w.encode_to_vec()) {
        crate::log::warn(format_args!("world: {e}"));
    }
}

fn chart(step_ms: &AtomicU32, actors: &AtomicU32) -> (f64, usize) {
    (
        step_ms.load(Ordering::Relaxed) as f64 / 1000.0,
        actors.load(Ordering::Relaxed) as usize,
    )
}

impl Engine {
    /// Take the settings that apply while running (at start, and when they are saved); `default_captures`: the data
    /// folder's `captures` ([`recording_of`]). The capture running follows a recording asked otherwise
    /// ([`Recorder::follow`]) without starting again.
    pub fn apply(&self, c: &crate::config::Config, default_captures: &Path) {
        self.recording.lock().set(recording_of(c, default_captures));
        {
            let mut tracker = self.tracker.lock();
            tracker.fights.idle = c.idle_secs;
            tracker.fights.record_fields = c.record_fields;
        }
        self.ext.lock().set_order(&c.extension_order);
        self.throttle.store(c.throttle_ui, Ordering::Relaxed);
        self.step_ms
            .store(crate::config::step_ms(c.chart_step), Ordering::Relaxed);
        self.chart_actors.store(c.chart_actors, Ordering::Relaxed);
        let history = self.store.lock().set_keep_days(c.history_days);
        prune_fights(history, c.history_days);
    }

    /// The fights of the profile in use.
    pub fn history(&self) -> Arc<History> {
        self.store.lock().history()
    }

    /// The profiles (profile.rs).
    pub fn store(&self) -> &Arc<Mutex<Store>> {
        &self.store
    }

    /// The chart's resolution (seconds a point) and how many actors it draws.
    pub fn chart(&self) -> (f64, usize) {
        chart(&self.step_ms, &self.chart_actors)
    }

    pub fn new(idle: f64, store: Store) -> Self {
        let mut tracker = Tracker::new(idle);
        tracker.progress =
            crate::progress::Book::new(crate::progress::load(&store.progress(), store.found()));
        tracker.chat = crate::chat::ChatBook::load(store.dir(), store.found());
        tracker.fights.keep = KEEP_IN_MEMORY;
        tracker.fights.number_from(store.first_id());
        tracker.fights.set_recording(true);
        // Who is who as any profile of the service kept it last: the connection it names tells whose it is again.
        let resume = resume_of(store.root(), store.region(), store.found());
        Self {
            store: Arc::new(Mutex::new(store)),
            resume: Arc::new(Mutex::new(resume)),
            tracker: Arc::new(Mutex::new(tracker)),
            ext: crate::tracker::no_extensions(),
            throttle: Arc::new(AtomicBool::new(true)),
            step_ms: Arc::new(AtomicU32::new(1000)),
            chart_actors: Arc::new(AtomicU32::new(mmk_meter::view::TIMELINE_ACTORS as u32)),
            running: Mutex::new(None),
            status: Arc::new(Mutex::new(Status {
                state: State::Idle,
                ..Default::default()
            })),
            recording: Default::default(),
        }
    }

    /// The engine at the app's start: `ext` the extensions loaded, and the settings `c` applied ([`Engine::apply`];
    /// `default_captures`: see there), the recording asked for among them.
    pub fn with_settings(
        store: Store,
        c: &crate::config::Config,
        ext: mmk_ext::host::Host,
        default_captures: &Path,
    ) -> Self {
        let engine = Self::new(c.idle_secs, store);
        *engine.ext.lock() = ext;
        engine.apply(c, default_captures);
        engine
    }

    pub fn stop(&self) {
        if let Some((stop, h)) = self.running.lock().take() {
            stop.store(true, Ordering::Relaxed);
            if h.join().is_err() {
                crate::log::error(format_args!("capture: the capture thread ended by a panic"));
            }
            self.save_current();
        }
    }

    /// Save the fight in progress (again, if it goes on later); written by the history's thread.
    pub fn save_current(&self) {
        let current = History::current(&self.tracker.lock().fights);
        self.history().save_current(current);
    }

    /// Stop capturing and save the fight in progress before returning.
    pub fn shutdown(&self) {
        if let Some((stop, h)) = self.running.lock().take() {
            stop.store(true, Ordering::Relaxed);
            if h.join().is_err() {
                crate::log::error(format_args!("capture: the capture thread ended by a panic"));
            }
        }
        let history = self.history();
        history.finish_all(&self.tracker.lock().fights);
        // Not handed to the core (nothing captured this run): kept as it was.
        let w = self
            .resume
            .lock()
            .take()
            .or_else(|| mmk_core::get().and_then(|d| d.resume_state()));
        history.wait();
        let mut store = self.store.lock();
        if let Some(w) = w {
            save_world(&store.world(), &w);
        }
        // Whose game it was never known: kept as the unknown account's.
        store.finish();
    }

    pub fn is_running(&self) -> bool {
        self.running
            .lock()
            .as_ref()
            .is_some_and(|(_, h)| !h.is_finished())
    }

    /// Stop capturing and wait (for the game, or for its traffic); `note` says what for.
    pub fn wait_for_game(&self, app: &AppHandle, note: Msg) {
        self.stop();
        let mut s = self.status.lock();
        *s = Status {
            state: State::Waiting,
            source: note,
            ..Default::default()
        };
        crate::web::emit(app, "status", s.clone());
    }

    pub fn start(&self, app: AppHandle, source: Source, port: u16) {
        // Held from stopping the capture before until the new one is in: two starts at once (the game watch and
        // `dev_replay`, say) would otherwise both spawn, the second overwriting the first's handle and leaving it
        // running unseen, two threads capturing the same packets.
        let mut running = self.running.lock();
        if let Some((stop, h)) = running.take() {
            stop.store(true, Ordering::Relaxed);
            if h.join().is_err() {
                crate::log::error(format_args!("capture: the capture thread ended by a panic"));
            }
            self.save_current();
        }
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = Ctx {
            app,
            stop: stop.clone(),
            tracker: self.tracker.clone(),
            ext: self.ext.clone(),
            store: self.store.clone(),
            throttle: self.throttle.clone(),
            step_ms: self.step_ms.clone(),
            chart_actors: self.chart_actors.clone(),
            status: self.status.clone(),
            port,
            resume: self.resume.clone(),
            heartbeat: Arc::new(Default::default()),
            recording: self.recording.clone(),
        };
        let h = std::thread::Builder::new()
            .name("mmk-capture".into())
            .spawn(move || ctx.run(source))
            .expect("spawn capture thread");
        *running = Some((stop, h));
    }
}

struct Ctx {
    app: AppHandle,
    stop: Arc<AtomicBool>,
    tracker: Arc<Mutex<Tracker>>,
    ext: Extensions,
    store: Arc<Mutex<Store>>,
    throttle: Arc<AtomicBool>,
    step_ms: Arc<AtomicU32>,
    chart_actors: Arc<AtomicU32>,
    status: Arc<Mutex<Status>>,
    port: u16,
    resume: Arc<Mutex<Option<v1::Resume>>>,
    /// Beaten by the capture loop; the watchdog says when it stops.
    heartbeat: Arc<crate::watchdog::Heartbeat>,
    recording: Arc<Mutex<Wanted>>,
}

/// Where packets come from: the core's own capture (and the recording made of it), or a recording played.
enum Packets {
    Live(Recorder<pcapfile::Writer<BufWriter<File>>>),
    #[cfg(feature = "dev")]
    Replay(Replay),
}

impl Packets {
    /// The recording made of live packets (`None`: a replay).
    fn recorder(&mut self) -> Option<&mut Recorder<pcapfile::Writer<BufWriter<File>>>> {
        match self {
            Packets::Live(rec) => Some(rec),
            #[cfg(feature = "dev")]
            Packets::Replay(_) => None,
        }
    }

    /// When a packet stamped `ts` reached us: its stamp, but for a replay, when it was let out.
    fn arrived(&self, ts: f64) -> f64 {
        match self {
            Packets::Live(_) => ts,
            #[cfg(feature = "dev")]
            Packets::Replay(r) => r.start.map_or(ts, |(unix, _)| {
                if r.speed > 0.0 {
                    unix + r.played(ts) / r.speed
                } else {
                    unix_now()
                }
            }),
        }
    }
}

/// A recording played at its pace (times `speed`). Packets keep their times in the recording, so
/// fights, timelines and DPS come out as they were at any speed, dated when they were recorded.
#[cfg(feature = "dev")]
struct Replay {
    /// The recordings, read one after another (pcap.rs).
    files: pcapfile::Files,
    /// Times faster than recorded; 0 = as fast as it can.
    speed: f64,
    /// When the first packet was let out (Unix seconds and as an `Instant`), and its time in the recording.
    start: Option<(f64, Instant)>,
    first: f64,
    /// Time in the recordings not waited for: of the gaps between one recording and the next.
    skipped: f64,
    /// Time of the last packet let out, and whether the next comes from another recording.
    last: f64,
    switched: bool,
    next: Option<(f64, Vec<u8>)>,
    data: Vec<u8>,
}

/// The longest wait between one recording and the next (at the speed played).
#[cfg(feature = "dev")]
const MAX_GAP_SECS: f64 = 2.0;

#[cfg(feature = "dev")]
impl Replay {
    /// `files` one after another, at `speed` times their pace (0 = as fast as it can).
    fn new(files: impl IntoIterator<Item = PathBuf>, speed: f64) -> Result<Replay, Msg> {
        Ok(Replay {
            files: pcapfile::Files::new(files)?,
            speed,
            start: None,
            first: 0.0,
            skipped: 0.0,
            last: 0.0,
            switched: false,
            next: None,
            data: vec![],
        })
    }

    fn next(&mut self) -> Result<Option<(f64, &[u8])>, Msg> {
        if self.next.is_none() {
            match self.files.next_packet()? {
                Some((ts, data, first)) => {
                    self.switched |= first && self.start.is_some();
                    self.next = Some((ts, data));
                }
                None => {
                    // Played to the end: stay as it is.
                    std::thread::sleep(Duration::from_millis(100));
                    return Ok(None);
                }
            }
        }
        let ts = self.next.as_ref().map_or(0.0, |p| p.0);
        if self.start.is_none() {
            self.start = Some((unix_now(), Instant::now()));
            self.first = ts;
        } else if std::mem::take(&mut self.switched) && self.speed > 0.0 {
            // Hours may lie between two recordings: wait at most MAX_GAP_SECS for the next.
            self.skipped += (ts - self.last - MAX_GAP_SECS * self.speed).max(0.0);
        }
        let (_, at) = self.start.unwrap();
        // Speed 0: as fast as it can.
        let due = at
            + Duration::from_secs_f64(if self.speed > 0.0 {
                (self.played(ts)).max(0.0) / self.speed
            } else {
                0.0
            });
        let now = Instant::now();
        if due > now {
            std::thread::sleep((due - now).min(Duration::from_millis(20)));
            return Ok(None);
        }
        let (_, data) = self.next.take().unwrap();
        self.data = data;
        self.last = ts;
        Ok(Some((ts, &self.data)))
    }

    /// Recording time from the first packet to `ts`, less what was not waited for.
    fn played(&self, ts: f64) -> f64 {
        ts - self.first - self.skipped
    }
}

/// Delete recordings beyond `keep`, leaving room for one more when keeping by count.
fn prune(dir: &Path, keep: Keep, now: SystemTime) {
    let Some(rd) = crate::fs::read_dir("recordings", dir) else {
        return;
    };
    let mut old: Vec<(SystemTime, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "pcap"))
        .map(|e| {
            (
                e.metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(UNIX_EPOCH),
                e.path(),
            )
        })
        .collect();
    old.sort();
    let doomed: Vec<&PathBuf> = match keep {
        Keep::Days(d) => {
            let cutoff = now - Duration::from_secs(d as u64 * 86_400);
            old.iter()
                .filter(|(t, _)| *t < cutoff)
                .map(|(_, p)| p)
                .collect()
        }
        Keep::Count(n) => old
            .iter()
            .take((old.len() + 1).saturating_sub(n))
            .map(|(_, p)| p)
            .collect(),
    };
    for p in doomed {
        crate::fs::remove("recordings", p, false);
    }
}

fn open_recording(
    rec: &Recording,
    linktype: u32,
) -> Result<pcapfile::Writer<BufWriter<File>>, String> {
    std::fs::create_dir_all(&rec.dir).map_err(|e| format!("{}: {e}", rec.dir.display()))?;
    prune(&rec.dir, rec.keep, SystemTime::now());
    let name = local_stamp(unix_now());
    let path = rec.dir.join(format!("{name}.pcap"));
    let f = File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    pcapfile::Writer::new(BufWriter::new(f), linktype)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn local(unix: f64) -> windows_sys::Win32::Foundation::SYSTEMTIME {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let t = (unix * 1e7) as u64 + 116_444_736_000_000_000;
    let ft = FILETIME {
        dwLowDateTime: t as u32,
        dwHighDateTime: (t >> 32) as u32,
    };
    let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) =
        unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc);
        SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local);
    }
    local
}

/// The local time of day, in minutes from midnight.
pub(crate) fn local_minute(unix: f64) -> u32 {
    let l = local(unix);
    l.wHour as u32 * 60 + l.wMinute as u32
}

/// Local time as YYYYMMDD-HHMMSS.
pub(crate) fn local_stamp(unix: f64) -> String {
    let l = local(unix);
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond
    )
}

/// Local time as YYYY-MM-DD HH:MM:SS.mmm.
pub(crate) fn local_time(unix: f64) -> String {
    let l = local(unix);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond, l.wMilliseconds
    )
}

/// Where to append one status line a second (`MMK_STATUS_LOG`, for tools/measure.ps1), read once.
fn status_log() -> Option<&'static PathBuf> {
    static PATH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| std::env::var_os("MMK_STATUS_LOG").map(PathBuf::from))
        .as_ref()
}

impl Ctx {
    /// Recording the packets stopped (or never began): said in the log and in the status bar. The recording is the
    /// only source history can be rebuilt from, so this must not go unseen.
    fn recording_failed(&self, what: &str, e: &str) {
        crate::log::error(format_args!(
            "recording: {what} failed, packets are not being saved: {e}"
        ));
        let mut s = self.status.lock();
        set_warning(&mut s.warnings, WarnKind::Recording, Some(e.to_string()));
        crate::web::emit(&self.app, "status", s.clone());
    }

    /// Say what the recording did ([`Recorder::follow`]): what failed, in the log; the status bar's warning as
    /// [`warning_after`] says (a recording that failed before is not this one's trouble).
    fn set_error(&self, e: Msg) {
        crate::log::error(format_args!("capture: {e}"));
        let mut s = self.status.lock();
        s.state = State::Error;
        s.error = Some(e);
        crate::web::emit(&self.app, "status", s.clone());
    }

    fn run(self, source: Source) {
        let name = match &source {
            Source::Live { description, .. } => Msg::text(description),
            #[cfg(feature = "dev")]
            Source::Replay { path, .. } => {
                Msg::with("status.replaying", &[("path", &path.display())])
            }
        };
        let Some(dec) = mmk_core::get() else {
            return self.set_error(mmk_core::missing());
        };
        {
            let mut s = self.status.lock();
            *s = Status {
                state: State::Live,
                source: name.clone(),
                ..Default::default()
            };
        }
        crate::log::info(format_args!("capture: start on {name}"));
        let _watchdog = crate::watchdog::start(
            self.heartbeat.clone(),
            self.status.clone(),
            self.app.clone(),
        );
        // Who is who as the last run left it; a replay comes out the same every time: nothing taken over.
        let resume = self.resume.lock().take();
        #[cfg(feature = "dev")]
        let resume = if matches!(source, Source::Replay { .. }) {
            Some(v1::Resume::default())
        } else {
            resume
        };
        if let Some(r) = resume
            && let Err(e) = dec.ask(request::Kind::Resume(r))
        {
            crate::log::warn(format_args!("capture: resume: {e}"));
        }
        match source {
            Source::Live { device, .. } => {
                let rec = Recorder::new(self.recording.clone());
                self.pump(&dec, Packets::Live(rec), Some(device))
            }
            #[cfg(feature = "dev")]
            Source::Replay { path, speed } => {
                // A folder: its recordings one after another, in name (= time) order.
                let files: Vec<PathBuf> = match std::fs::read_dir(&path) {
                    Ok(dir) => {
                        let mut f: Vec<PathBuf> = dir
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| p.extension().is_some_and(|x| x == "pcap"))
                            .collect();
                        f.sort();
                        f
                    }
                    Err(_) => vec![path],
                };
                match Replay::new(files, speed) {
                    Ok(r) => self.pump(&dec, Packets::Replay(r), None),
                    Err(e) => self.set_error(Msg::text(e)),
                }
            }
        }
    }

    /// Have the core capture on `device` (or be fed the replay's packets), and count what it reads until stopped.
    fn pump(&self, dec: &Core, mut src: Packets, device: Option<String>) {
        // No raw packets yet: a live capture's recording tells the core as it starts (`start_live`).
        let started = Tracker::connect(&self.ext, dec, false).and_then(|rx| {
            if let (Some(d), Some(rec)) = (&device, src.recorder()) {
                let (followed, started) = start_live(
                    dec,
                    rec,
                    open_live,
                    prune_now,
                    |tap| Tracker::options(&self.ext, tap),
                    d,
                    self.port,
                );
                show_followed(&self.app, &self.status, followed);
                started?;
            }
            Ok(rx)
        });
        match started {
            Ok(rx) => self.count(dec, &mut src, &rx),
            Err(e) => self.set_error(Msg::text(e)),
        }
        // `count` also ends by an early return: the loop is not running, whichever way it ended.
        self.heartbeat.pause();
        if device.is_some()
            && let Err(e) = dec.ask(request::Kind::StopCapture(v1::StopCapture {}))
        {
            crate::log::warn(format_args!("core: stop: {e}"));
        }
        Tracker::disconnect(dec);
        if let Some(rec) = src.recorder()
            && let Err(e) = rec.flush()
        {
            // The last second of the recording is lost; this run's recording stops here anyway.
            self.recording_failed("flush", &e);
        }
    }

    fn count(&self, dec: &Core, src: &mut Packets, rx: &Receiver<v1::Events>) {
        let mut sampler = Sampler::new();
        let mut dirty = false;
        let mut history_dirty = true;
        let mut last_emit = Instant::now() - EMIT_MIN;
        let mut last_status = Instant::now();
        // The kinds the core last said look moved (`Status.drifted_kinds`).
        let mut drifted: Vec<v1::DriftedKind> = vec![];
        // The status log (`status_log`) could not be written last time: said once until it works again.
        let mut status_log_failed = false;
        let (mut lat_sum, mut lat_n, mut lat_max) = (0.0f64, 0u32, 0.0f64);
        let mut core = v1::Status::default();
        #[cfg(feature = "dev")]
        let mut first = true;
        let mut last_flush = Instant::now();
        let mut stopping = false;
        // The progress file's trouble told to the page, if any: told gone once it is over.
        let mut progress_problem: Option<crate::msg::Msg> = None;
        loop {
            self.heartbeat.beat();
            // What the core's callbacks could not pass on (they only count: no file is written there).
            for l in dec.lost_news() {
                crate::log::warn(format_args!("core callback: {l}"));
            }
            if self.stop.load(Ordering::Relaxed) && !stopping {
                // What the core still has comes in after it stops capturing; fed packets (a replay) are ended
                // instead, so what the core held back for packets to come is handed over.
                stopping = true;
                let stop = match &*src {
                    Packets::Live(_) => dec.ask(request::Kind::StopCapture(v1::StopCapture {})),
                    #[cfg(feature = "dev")]
                    Packets::Replay(_) => mmk_core::EndFeed::end_feed(&*dec),
                };
                if let Err(e) = stop {
                    crate::log::warn(format_args!("core: stop: {e}"));
                }
            }
            #[cfg(feature = "dev")]
            if let (Packets::Replay(r), false) = (&mut *src, stopping) {
                match r.next() {
                    Ok(Some((ts, data))) => {
                        if let Err(e) =
                            dec.feed(ts, data.to_vec(), std::mem::take(&mut first), self.port)
                        {
                            return self.set_error(Msg::text(e));
                        }
                    }
                    Ok(None) => {}
                    Err(e) => return self.set_error(e),
                }
            }
            let mut got: Vec<v1::Events> = match (&*src, stopping) {
                (Packets::Live(_), false) => match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(b) => vec![b],
                    Err(RecvTimeoutError::Timeout) => vec![],
                    Err(RecvTimeoutError::Disconnected) => return,
                },
                _ => vec![],
            };
            got.extend(rx.try_iter());
            let mut news = Default::default();
            // Live, a fight over closes when the idle time is up, not only when the next hit comes.
            let now = matches!(&*src, Packets::Live(_)).then(unix_now);
            let mut applied =
                crate::tracker::apply_at(&self.tracker, &self.ext, got, &mut news, now);
            // Written once the tracker is unlocked: a slow disk does not hold up capturing.
            applied.save(&self.store.lock().history());
            // Whose game it is, told: the profile in use follows (once no fight is being recorded). A move first waits
            // for the saves asked so far: waited for here, with nothing locked, not inside the move under the locks
            // capturing needs.
            let due = {
                let mut tracker = self.tracker.lock();
                let mut store = self.store.lock();
                crate::profile::told(&mut store, &mut tracker);
                store.due(&tracker)
            };
            if let Some(history) = due {
                history.wait();
            }
            let moved = {
                let mut tracker = self.tracker.lock();
                let moved = crate::profile::follow(&mut self.store.lock(), &mut tracker);
                if moved {
                    // What `apply_at` took was the profile left behind: what is kept now is the new profile's
                    // (and whether its file may be written), so that is what is saved and shown.
                    applied.progress = Some(tracker.progress.progress.clone());
                    applied.progress_writable = tracker.progress.writable();
                }
                moved
            };
            if moved {
                history_dirty = true;
                // Whose game it is, kept with the world at once: a run ending in any way before the next save
                // would otherwise leave a world without it, and the next run could not tell whose game it is.
                if let Some(w) = dec.resume_state() {
                    keep_world(&self.store, &w);
                }
                crate::profile_changed(&self.app);
            }
            let News {
                status,
                raw,
                ended,
                core_resets,
            } = news;
            if core_resets > 0 {
                self.status.lock().core_resets += core_resets;
            }
            if !applied.chat.is_empty() {
                let (region, dir) = {
                    let s = self.store.lock();
                    (s.region().to_string(), s.dir().to_path_buf())
                };
                for f in std::mem::take(&mut applied.chat) {
                    if let Err(e) = crate::chat::append(&dir, f.guild, f.name.as_deref(), &f.lines)
                    {
                        crate::log::warn(format_args!("guild chat: {e}"));
                    }
                    let name = f.name.unwrap_or_default();
                    crate::web::emit(
                        &self.app,
                        "guild-chat",
                        crate::chat::ChatHeard {
                            region: region.clone(),
                            guild: f.guild.to_string(),
                            name,
                            lines: f.lines,
                        },
                    );
                }
            }
            if !applied.published.is_empty() {
                crate::ext::emit(&self.app, std::mem::take(&mut applied.published));
            }
            if let Some(st) = status {
                core = st;
            }
            if let Some(rec) = src.recorder() {
                let followed = rec.follow(open_live, prune_now, |tap| {
                    set_tap(dec, Tracker::options(&self.ext, tap))
                });
                show_followed(&self.app, &self.status, followed);
                if let Err(e) = rec.write(raw.iter().map(|p| (p.ts, &p.data[..]))) {
                    self.recording_failed("write", &e);
                }
                if last_flush.elapsed() >= Duration::from_secs(1) {
                    last_flush = Instant::now();
                    if let Err(e) = rec.flush() {
                        self.recording_failed("flush", &e);
                    }
                }
            }
            // A fight dropped once idle comes with no packet.
            dirty |= applied.change.closed;
            history_dirty |= applied.history_changed();
            // Also in a batch with no facts: the profile may change once a fight ends, with no packet.
            if let Some(p) = applied.progress.take() {
                let (path, found) = {
                    let s = self.store.lock();
                    (s.progress(), s.found().clone())
                };
                let (p, now) =
                    crate::progress::keep(&path, p, applied.progress_writable, &found, |k| {
                        self.tracker.lock().progress.reread(k)
                    });
                let trouble = match now {
                    crate::progress::Saved::Written | crate::progress::Saved::Reopened => None,
                    crate::progress::Saved::Unreadable => {
                        Some(crate::msg::Msg::key("err.progress.unreadable"))
                    }
                    crate::progress::Saved::Unwritable => {
                        Some(crate::msg::Msg::key("err.progress.unwritable"))
                    }
                };
                // No path in it: it holds the Windows user name, and web clients get it too.
                self.app
                    .state::<crate::web::Standing>()
                    .change(progress_problem.as_ref(), trouble.as_ref());
                progress_problem = trouble;
                crate::overlay::progress(&self.app, &p);
                crate::web::emit(&self.app, "progress", p);
            }
            if let Some(ts) = applied.last_t {
                let c = applied.change;
                dirty |= c.updated;
                if let Some(w) = (c.world || c.closed).then(|| dec.resume_state()).flatten() {
                    keep_world(&self.store, &w);
                }
                if let Some(c) = applied.character.take() {
                    crate::web::emit(&self.app, "character", c);
                }
                if let Some(m) = applied.map.take() {
                    crate::overlay::minimap(&self.app, &m);
                }
                // Kernel timestamp → now.
                let lat = (unix_now() - src.arrived(ts)) * 1000.0;
                lat_sum += lat;
                lat_n += 1;
                lat_max = lat_max.max(lat);
            }
            if let Some(e) = ended {
                return self.set_error(Msg::text(e));
            }
            if stopping {
                break;
            }
            let history = self.store.lock().history();
            history.tick();
            // The meter is made only for someone to show it (the window, web clients, the ranking window); it
            // waits until then. Saved fights played again are asked for by each viewer, not sent from here.
            let show =
                dirty && (crate::web::meter_wanted() || crate::overlay::meter_wanted(&self.app));
            if (show || history_dirty)
                && (!self.throttle.load(Ordering::Relaxed) || last_emit.elapsed() >= EMIT_MIN)
            {
                let tracker = self.tracker.lock();
                let (step, actors) = chart(&self.step_ms, &self.chart_actors);
                let v = show
                    .then(|| meter_view(&tracker.fights, &tracker.fights.current, step, actors));
                let hist = history_dirty.then(|| history.summaries(summaries(&tracker.fights)));
                drop(tracker);
                if let Some(v) = v {
                    crate::web::emit_meter(&self.app, v);
                    dirty = false;
                }
                if let Some(h) = hist {
                    crate::web::emit(&self.app, "history", h);
                    history_dirty = false;
                }
                last_emit = Instant::now();
            }
            if last_status.elapsed() >= STATUS_EVERY {
                last_status = Instant::now();
                let usage = sampler.sample();
                let (in_combat, fight, idle) = {
                    let tracker = self.tracker.lock();
                    (
                        in_combat(&tracker.fights.current, tracker.fights.idle, unix_now()),
                        tracker.fights.current.id,
                        tracker.fights.idle,
                    )
                };
                let mut s = self.status.lock();
                if in_combat != s.in_combat {
                    if in_combat {
                        crate::log::info(format_args!("fight: {fight} going on"));
                    } else {
                        crate::log::info(format_args!("fight: over (no hits for {idle} s)"));
                    }
                }
                s.in_combat = in_combat;
                s.packets = core.packets;
                s.frames = core.frames;
                s.messages = core.messages;
                s.flows = core.flows as usize;
                s.gaps = core.gaps;
                s.dropped = core.dropped;
                s.unreadable = core.unreadable;
                let warn = unreadable_warning(core.unreadable, core.messages);
                set_warning(&mut s.warnings, WarnKind::Unreadable, warn);
                if core.drifted_kinds != drifted {
                    // Which kinds, for whoever reads the log (B6): said each time the list changes.
                    drifted = core.drifted_kinds.clone();
                    crate::log::warn(format_args!(
                        "core: drifted kinds: {}",
                        drift_list(&drifted)
                    ));
                }
                let drift = drift_warning(drifted.len());
                set_warning(&mut s.warnings, WarnKind::Drifted, drift);
                s.latency_avg_ms = if lat_n > 0 {
                    lat_sum / lat_n as f64
                } else {
                    0.0
                };
                s.latency_max_ms = lat_max;
                s.usage = usage;
                let store = self.store.lock();
                s.profile = store.info();
                s.unidentified = !store.known() && core.flows > 0;
                drop(store);

                crate::web::emit(&self.app, "status", s.clone());
                if let Some(p) = status_log() {
                    use std::io::Write;
                    let written = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(p)
                        .and_then(|mut f| {
                            let line = serde_json::to_string(&*s).map_err(std::io::Error::other)?;
                            writeln!(f, "{line}")
                        });
                    // Said once a run, then again only after it worked: it is tried each second.
                    match written {
                        Err(e) if !status_log_failed => {
                            status_log_failed = true;
                            crate::log::warn(format_args!("status log: {}: {e}", p.display()));
                        }
                        Err(_) => {}
                        Ok(()) => status_log_failed = false,
                    }
                }
                (lat_sum, lat_n, lat_max) = (0.0, 0, 0.0);
            }
        }
        self.heartbeat.pause();
        let mut s = self.status.lock();
        s.state = State::Idle;
        s.in_combat = false;
        crate::log::info(format_args!(
            "capture: stopped ({} packets, {} dropped, {} gaps)",
            s.packets, s.dropped, s.gaps
        ));
        crate::web::emit(&self.app, "status", s.clone());
    }
}

/// The share of the core's messages that, unread, is said in the bar: 1 in [`UNREADABLE_SHARE`]. Chosen, not measured:
/// how many unreadable messages a recording of a game this build understands has is unknown (listed in the PR).
pub(crate) const UNREADABLE_SHARE: u64 = 100;

/// The bar's words for `drifted` kinds of message that look moved (the number), when there are any: the core
/// judges it (contract `Status.drifted_kinds`), so any is told.
fn drift_warning(drifted: usize) -> Option<String> {
    (drifted > 0).then(|| drifted.to_string())
}

/// The kinds for the log, each with why ("<kind> silent", "<kind> empty"); "none" when the list is empty (the
/// drift is over).
fn drift_list(kinds: &[v1::DriftedKind]) -> String {
    if kinds.is_empty() {
        return "none".into();
    }
    let why = |w: i32| match v1::DriftWhy::try_from(w) {
        Ok(v1::DriftWhy::Silent) => "silent",
        Ok(v1::DriftWhy::Empty) => "empty",
        _ => "unspecified",
    };
    kinds
        .iter()
        .map(|k| format!("{} {}", k.kind, why(k.why)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The bar's words for `unreadable` of `messages` unread ("n / m"), when that is at least 1 in [`UNREADABLE_SHARE`].
fn unreadable_warning(unreadable: u64, messages: u64) -> Option<String> {
    (unreadable > 0 && unreadable * UNREADABLE_SHARE >= messages.max(1))
        .then(|| format!("{unreadable} / {messages}"))
}

/// A fight is going on at `now`: `current` has hits, the last that keeps it going less than `idle` seconds ago (a
/// fight is closed only by the first hit after that, or a change of zone).
fn in_combat(current: &mmk_meter::Fight, idle: f64, now: f64) -> bool {
    !current.is_empty() && now - current.active < idle
}

#[cfg(test)]
mod tests {
    use mmk_proto::{Message, v1};
    use std::time::{Duration, SystemTime};

    mod recording {
        use super::super::*;
        use crate::config::Config;
        use std::cell::{Cell, RefCell};

        /// A recording in memory: what was written, whether it was flushed, and a flush that fails.
        #[derive(Default)]
        struct Buf {
            name: String,
            packets: Vec<f64>,
            flushed: Rc<Cell<usize>>,
            fail_flush: bool,
            fail_write: bool,
        }
        use std::rc::Rc;

        impl Sink for Buf {
            fn write(&mut self, ts: f64, _: &[u8]) -> std::io::Result<()> {
                if self.fail_write {
                    return Err(std::io::Error::other("disk full"));
                }
                self.packets.push(ts);
                Ok(())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.flushed.set(self.flushed.get() + 1);
                if self.fail_flush {
                    return Err(std::io::Error::other("disk full"));
                }
                Ok(())
            }
        }

        fn rec(dir: &str, keep: Keep) -> Option<Recording> {
            Some(Recording {
                dir: PathBuf::from(dir),
                keep,
            })
        }

        /// One step of the capture loop: what it opened, pruned and told the core.
        struct Step {
            followed: Followed,
            opened: Vec<PathBuf>,
            pruned: Vec<Keep>,
            tap: Option<bool>,
        }

        fn step(r: &mut Recorder<Buf>, flushed: &Rc<Cell<usize>>) -> Step {
            let opened = RefCell::new(Vec::new());
            let pruned = RefCell::new(Vec::new());
            let tap = Cell::new(None);
            let followed = r.follow(
                |x| {
                    opened.borrow_mut().push(x.dir.clone());
                    if x.dir.ends_with("unwritable") {
                        return Err("denied".into());
                    }
                    Ok(Buf {
                        name: x.dir.display().to_string(),
                        flushed: flushed.clone(),
                        ..Default::default()
                    })
                },
                |x| pruned.borrow_mut().push(x.keep),
                |t| tap.set(Some(t)),
            );
            Step {
                followed,
                opened: opened.into_inner(),
                pruned: pruned.into_inner(),
                tap: tap.get(),
            }
        }

        #[test]
        fn asking_the_same_recording_again_changes_nothing() {
            let mut w = Wanted::default();
            assert!(w.set(rec("a", Keep::Days(7))));
            assert_eq!(w.generation, 1);
            assert!(!w.set(rec("a", Keep::Days(7))));
            assert_eq!(w.generation, 1, "not followed again");
            assert!(w.set(rec("a", Keep::Days(3))));
            assert!(w.set(None));
            assert_eq!((w.generation, w.recording.clone()), (3, None));
        }

        /// Turned on, moved and turned off mid-capture (a dev build: the maintainer's own runs record): each
        /// time the file open ends, the one asked for opens, and the core is told whether to hand over raw
        /// packets, all without capture starting again.
        #[test]
        fn a_capture_running_follows_the_recording_asked_for() {
            let wanted = Arc::new(Mutex::new(Wanted::default()));
            let flushed = Rc::new(Cell::new(0));
            let mut r = Recorder::<Buf>::new(wanted.clone());
            // At start, none asked for.
            let s = step(&mut r, &flushed);
            assert_eq!(s.followed, Followed::Switched(vec![]));
            assert_eq!((s.opened.len(), s.tap), (0, Some(false)));
            assert!(r.write([(1.0, &b"x"[..])]).is_ok(), "nothing to write to");

            wanted.lock().set(rec("a", Keep::Days(7)));
            let s = step(&mut r, &flushed);
            assert_eq!(s.followed, Followed::Switched(vec![]));
            assert_eq!(s.opened, [PathBuf::from("a")]);
            assert_eq!(s.tap, Some(true), "the core hands over raw packets");
            r.write([(2.0, &b"x"[..]), (3.0, &b"y"[..])]).unwrap();
            assert_eq!(r.out.as_ref().unwrap().packets, [2.0, 3.0]);

            // Nothing changed: the same file goes on.
            let s = step(&mut r, &flushed);
            assert_eq!(
                (s.followed, s.opened.len(), s.tap),
                (Followed::Same, 0, None)
            );

            wanted.lock().set(rec("b", Keep::Days(7)));
            let s = step(&mut r, &flushed);
            assert_eq!(s.followed, Followed::Switched(vec![]));
            assert_eq!(flushed.get(), 1, "the one in `a` ended whole");
            assert_eq!(s.opened, [PathBuf::from("b")]);
            assert_eq!(s.tap, Some(true));
            assert_eq!(r.out.as_ref().unwrap().name, "b");

            wanted.lock().set(None);
            let s = step(&mut r, &flushed);
            assert_eq!(s.followed, Followed::Switched(vec![]));
            assert_eq!(flushed.get(), 2);
            assert_eq!(
                (s.opened.len(), s.tap),
                (0, Some(false)),
                "no more raw packets"
            );
            assert!(!r.is_open());
        }

        /// How many to keep changed: older ones go, the file open goes on (a new one would split a fight).
        #[test]
        fn only_a_new_limit_keeps_the_same_file() {
            let wanted = Arc::new(Mutex::new(Wanted::default()));
            let flushed = Rc::new(Cell::new(0));
            let mut r = Recorder::<Buf>::new(wanted.clone());
            wanted.lock().set(rec("a", Keep::Days(7)));
            step(&mut r, &flushed);
            r.write([(1.0, &b"x"[..])]).unwrap();
            wanted.lock().set(rec("a", Keep::Count(5)));
            let s = step(&mut r, &flushed);
            assert_eq!(s.followed, Followed::Same);
            assert_eq!(s.pruned, [Keep::Count(5)]);
            assert_eq!((s.opened.len(), s.tap, flushed.get()), (0, None, 0));
            r.write([(2.0, &b"x"[..])]).unwrap();
            assert_eq!(r.out.as_ref().unwrap().packets, [1.0, 2.0], "one file");
            // Then moved: the limit it was given goes with it.
            wanted.lock().set(rec("b", Keep::Count(5)));
            let s = step(&mut r, &flushed);
            assert_eq!(s.opened, [PathBuf::from("b")]);
            assert_eq!(s.pruned, [], "opening prunes (open_recording)");
        }

        /// What fails is told, and the core is told no recording is open.
        #[test]
        fn a_recording_that_fails_is_told() {
            let wanted = Arc::new(Mutex::new(Wanted::default()));
            let flushed = Rc::new(Cell::new(0));
            let mut r = Recorder::<Buf>::new(wanted.clone());
            wanted.lock().set(rec("a", Keep::Days(7)));
            step(&mut r, &flushed);
            r.out.as_mut().unwrap().fail_flush = true;
            wanted.lock().set(rec("unwritable", Keep::Days(7)));
            let s = step(&mut r, &flushed);
            assert_eq!(
                s.followed,
                Followed::Switched(vec![
                    ("flush", "disk full".into()),
                    ("open", "denied".into())
                ])
            );
            assert_eq!(s.tap, Some(false));
            // Another folder saved: recording again.
            wanted.lock().set(rec("a", Keep::Days(7)));
            let s = step(&mut r, &flushed);
            assert_eq!((s.opened, s.tap), (vec![PathBuf::from("a")], Some(true)));
            // A flush that fails ends the recording.
            r.out.as_mut().unwrap().fail_flush = true;
            assert_eq!(r.flush(), Err("disk full".into()));
            assert!(!r.is_open());
        }

        /// The extensions loaded at start are the engine's (what the extensions' commands and capturing use).
        #[test]
        fn the_extensions_at_start_are_the_engines() {
            let dir = tempfile::tempdir().unwrap();
            let exts = dir.path().join("extensions");
            std::fs::create_dir_all(&exts).unwrap();
            // Not a zip: listed, with why it did not load.
            std::fs::write(exts.join("broken.zip"), b"nope").unwrap();
            let host = mmk_ext::host::Host::load(
                &mmk_ext::host::Folders {
                    extensions: &exts,
                    unpack: &dir.path().join("unpack"),
                    data: &dir.path().join("data"),
                },
                "0.0.0",
                &crate::texts::languages(),
                &[],
                &Default::default(),
            );
            let engine = Engine::with_settings(
                Store::open(dir.path().join("profiles"), "tw", 30, Default::default()),
                &Config::default(),
                host,
                &dir.path().join("captures"),
            );
            let listed = engine.ext.lock().list();
            assert_eq!(listed.len(), 1);
            assert!(listed[0].error.is_some() && listed[0].source.ends_with("broken.zip"));
        }

        /// The settings at start (`setup`: `Engine::with_settings`) and those saved (`change_config`:
        /// `Engine::apply`) are what the capture follows.
        #[test]
        fn the_settings_applied_ask_for_the_recording() {
            let dir = tempfile::tempdir().unwrap();
            let default = dir.path().join("captures");
            let mut c = Config {
                save_captures: true,
                ..Default::default()
            };
            let engine = Engine::with_settings(
                Store::open(dir.path().join("data"), "tw", 30, Default::default()),
                &c,
                Default::default(),
                &default,
            );
            let generation = || engine.recording.lock().generation;
            let asked = engine.recording.lock().recording.clone();
            if !RECORDS {
                assert_eq!(asked, None, "release builds do not record");
                return;
            }
            assert_eq!(
                asked,
                Some(Recording {
                    dir: default.clone(),
                    keep: c.keep()
                }),
                "recording from the start"
            );
            let g = generation();
            // Saved again as it is (a notification setting changed, say): nothing to follow.
            engine.apply(&c, &default);
            assert_eq!(generation(), g);
            c.capture_dir = dir.path().join("elsewhere").display().to_string();
            engine.apply(&c, &default);
            assert_eq!(generation(), g + 1);
            assert_eq!(
                engine
                    .recording
                    .lock()
                    .recording
                    .as_ref()
                    .map(|r| r.dir.clone()),
                Some(dir.path().join("elsewhere"))
            );
            c.save_captures = false;
            engine.apply(&c, &default);
            assert_eq!(
                (generation(), engine.recording.lock().recording.clone()),
                (g + 2, None)
            );
        }

        /// A core that keeps what it is asked, and refuses to start capturing if told to.
        #[derive(Default)]
        struct Asked {
            requests: RefCell<Vec<request::Kind>>,
            refuse_start: bool,
        }

        impl Requests for Asked {
            fn call(&self, k: request::Kind) -> Result<v1::response::Kind, String> {
                let refuse = self.refuse_start && matches!(k, request::Kind::StartCapture(_));
                self.requests.borrow_mut().push(k);
                if refuse {
                    return Err("no adapter".into());
                }
                Ok(v1::response::Kind::Ack(Default::default()))
            }
        }

        /// What was asked of the core: whether raw packets are handed over, and the capture.
        fn started(core: &Asked) -> Vec<String> {
            core.requests
                .borrow()
                .iter()
                .map(|k| match k {
                    request::Kind::SetOptions(o) => format!("tap {}", o.tap),
                    request::Kind::StartCapture(s) => format!("capture {} {}", s.device, s.port),
                    k => format!("{k:?}"),
                })
                .collect()
        }

        fn start(
            core: &Asked,
            r: &mut Recorder<Buf>,
            flushed: &Rc<Cell<usize>>,
        ) -> (Followed, Result<(), String>) {
            start_live(
                core,
                r,
                |x| {
                    if x.dir.ends_with("unwritable") {
                        return Err("denied".into());
                    }
                    Ok(Buf {
                        name: x.dir.display().to_string(),
                        flushed: flushed.clone(),
                        ..Default::default()
                    })
                },
                |_| (),
                |tap| v1::SetOptions {
                    tap,
                    ..Default::default()
                },
                "nic",
                16000,
            )
        }

        /// Capture starting with a recording asked for: it opens first, and the core hands over raw packets from
        /// the capture's first packet (the recording is not left with only its header).
        #[test]
        fn a_recording_asked_for_has_the_capture_from_its_start() {
            let wanted = Arc::new(Mutex::new(Wanted::default()));
            wanted.lock().set(rec("a", Keep::Days(7)));
            let flushed = Rc::new(Cell::new(0));
            let mut r = Recorder::<Buf>::new(wanted.clone());
            let core = Asked::default();
            assert_eq!(
                start(&core, &mut r, &flushed),
                (Followed::Switched(vec![]), Ok(()))
            );
            assert!(r.is_open());
            assert_eq!(started(&core), ["tap true", "capture nic 16000"]);
            // The capture loop's first round: nothing changed, nothing told again.
            assert_eq!(step(&mut r, &flushed).tap, None);
        }

        #[test]
        fn a_capture_with_no_recording_has_no_raw_packets() {
            let wanted = Arc::new(Mutex::new(Wanted::default()));
            let flushed = Rc::new(Cell::new(0));
            let mut r = Recorder::<Buf>::new(wanted.clone());
            let core = Asked::default();
            assert_eq!(start(&core, &mut r, &flushed).0, Followed::Switched(vec![]));
            assert_eq!(started(&core), ["tap false", "capture nic 16000"]);
            // Not opened (or told) again each round of the capture loop: release builds never record.
            let s = step(&mut r, &flushed);
            assert_eq!(
                (s.followed, s.opened.len(), s.tap),
                (Followed::Same, 0, None)
            );
        }

        /// The recording opened or failed is said even when the capture does not start.
        #[test]
        fn a_capture_that_does_not_start_still_says_its_recording() {
            let wanted = Arc::new(Mutex::new(Wanted::default()));
            wanted.lock().set(rec("unwritable", Keep::Days(7)));
            let flushed = Rc::new(Cell::new(0));
            let mut r = Recorder::<Buf>::new(wanted.clone());
            let core = Asked {
                refuse_start: true,
                ..Default::default()
            };
            let (followed, ok) = start(&core, &mut r, &flushed);
            assert_eq!(
                followed,
                Followed::Switched(vec![("open", "denied".into())])
            );
            assert_eq!(ok, Err("no adapter".into()));
            assert_eq!(started(&core), ["tap false", "capture nic 16000"]);
        }

        /// The status bar: the new recording not opening is shown; the old one failing its last flush only logged.
        #[test]
        fn only_a_recording_that_does_not_open_is_warned_of() {
            assert_eq!(warning_after(&[]), None);
            assert_eq!(warning_after(&[("flush", "disk full".into())]), None);
            assert_eq!(
                warning_after(&[("flush", "disk full".into()), ("open", "denied".into())]),
                Some("denied".into())
            );
        }

        /// A switch tells the status bar: a recording that did not open is warned of, one that opened takes the
        /// warning off; other warnings stay.
        #[test]
        fn a_switch_sets_or_clears_the_recording_warning() {
            let mut s = Status::default();
            set_warning(&mut s.warnings, WarnKind::Stalled, Some("x".into()));
            recording_switched(
                &mut s,
                &[("flush", "disk full".into()), ("open", "denied".into())],
            );
            let kinds = |s: &Status| -> Vec<(WarnKind, String)> {
                s.warnings
                    .iter()
                    .map(|w| (w.kind, w.detail.clone()))
                    .collect()
            };
            assert_eq!(
                kinds(&s),
                [
                    (WarnKind::Stalled, "x".to_string()),
                    (WarnKind::Recording, "denied".to_string())
                ]
            );
            recording_switched(&mut s, &[]);
            assert_eq!(kinds(&s), [(WarnKind::Stalled, "x".to_string())]);
        }

        /// The recording followed (the capture loop): a switch changes the status, which is shown; the same one goes
        /// on, nothing to show.
        #[test]
        fn a_switch_is_shown_and_the_same_recording_is_not() {
            let status = Mutex::new(Status::default());
            assert!(followed_status(&status, Followed::Same).is_none());
            let shown =
                followed_status(&status, Followed::Switched(vec![("open", "denied".into())]))
                    .unwrap();
            assert_eq!(shown.warnings.len(), 1);
            assert_eq!(status.lock().warnings.len(), 1);
            let shown = followed_status(&status, Followed::Switched(vec![])).unwrap();
            assert!(shown.warnings.is_empty() && status.lock().warnings.is_empty());
        }

        /// A switch's status is sent to the app's window; the same recording going on sends nothing.
        #[test]
        fn a_switch_is_sent_to_the_window() {
            use tauri::Listener;
            let app = tauri::test::mock_app();
            let sent = Arc::new(Mutex::new(Vec::<String>::new()));
            let into = sent.clone();
            app.listen_any("status", move |e| into.lock().push(e.payload().to_string()));
            let status = Mutex::new(Status::default());
            show_followed(app.handle(), &status, Followed::Same);
            assert!(sent.lock().is_empty());
            show_followed(
                app.handle(),
                &status,
                Followed::Switched(vec![("open", "denied".into())]),
            );
            let sent = sent.lock();
            assert_eq!(sent.len(), 1, "{sent:?}");
            assert!(sent[0].contains("denied"), "{sent:?}");
        }

        /// Recordings older than the days kept are deleted now, the newer kept; other files stay.
        #[test]
        fn old_recordings_are_deleted_now() {
            let tmp = tempfile::tempdir().unwrap();
            let file = |name: &str, age_days: u64| {
                let p = tmp.path().join(name);
                let f = std::fs::File::create(&p).unwrap();
                f.set_modified(SystemTime::now() - Duration::from_secs(age_days * 86_400))
                    .unwrap();
                p
            };
            let (old, new, other) = (file("old.pcap", 3), file("new.pcap", 0), file("old.txt", 3));
            prune_now(&Recording {
                dir: tmp.path().to_path_buf(),
                keep: Keep::Days(2),
            });
            assert!(!old.exists() && new.exists() && other.exists());
        }

        /// A recording that did not open is not tried again each round; asked again (a save), it is.
        #[test]
        fn a_recording_that_did_not_open_waits_for_the_next_ask() {
            let wanted = Arc::new(Mutex::new(Wanted::default()));
            let flushed = Rc::new(Cell::new(0));
            let mut r = Recorder::<Buf>::new(wanted.clone());
            wanted.lock().set(rec("unwritable", Keep::Days(7)));
            assert_eq!(step(&mut r, &flushed).opened.len(), 1);
            let s = step(&mut r, &flushed);
            assert_eq!(
                (s.followed, s.opened.len(), s.tap),
                (Followed::Same, 0, None)
            );
        }

        /// The limit changed twice: each change prunes, against the limit asked last.
        #[test]
        fn each_new_limit_prunes() {
            let wanted = Arc::new(Mutex::new(Wanted::default()));
            let flushed = Rc::new(Cell::new(0));
            let mut r = Recorder::<Buf>::new(wanted.clone());
            wanted.lock().set(rec("a", Keep::Days(7)));
            step(&mut r, &flushed);
            wanted.lock().set(rec("a", Keep::Count(5)));
            assert_eq!(step(&mut r, &flushed).pruned, [Keep::Count(5)]);
            wanted.lock().set(rec("a", Keep::Days(7)));
            assert_eq!(step(&mut r, &flushed).pruned, [Keep::Days(7)]);
            assert_eq!(flushed.get(), 0, "one file all along");
        }

        /// A write that fails ends the recording (said once, not at every packet after).
        #[test]
        fn a_write_that_fails_ends_the_recording() {
            let wanted = Arc::new(Mutex::new(Wanted::default()));
            let flushed = Rc::new(Cell::new(0));
            let mut r = Recorder::<Buf>::new(wanted.clone());
            wanted.lock().set(rec("a", Keep::Days(7)));
            step(&mut r, &flushed);
            r.out.as_mut().unwrap().fail_write = true;
            assert_eq!(r.write([(1.0, &b"x"[..])]), Err("disk full".into()));
            assert!(!r.is_open());
            assert_eq!(r.write([(2.0, &b"x"[..])]), Ok(()));
        }
    }

    #[test]
    fn unread_messages_are_warned_of_from_one_in_a_hundred() {
        assert_eq!(super::drift_warning(0), None);
        assert_eq!(super::drift_warning(3), Some("3".into()));
        assert_eq!(super::drift_list(&[]), "none");
        let k = |kind: &str, why: v1::DriftWhy| v1::DriftedKind {
            kind: kind.into(),
            why: why as i32,
        };
        assert_eq!(
            super::drift_list(&[k("A", v1::DriftWhy::Silent), k("B", v1::DriftWhy::Empty)]),
            "A silent, B empty"
        );
        assert_eq!(super::unreadable_warning(0, 0), None);
        assert_eq!(super::unreadable_warning(0, 500), None);
        assert_eq!(super::unreadable_warning(4, 500), None);
        assert_eq!(super::unreadable_warning(5, 500), Some("5 / 500".into()));
        assert_eq!(super::unreadable_warning(1, 0), Some("1 / 0".into()));
    }

    #[test]
    fn a_warning_replaces_its_kind_and_none_takes_it_out() {
        use super::{WarnKind, set_warning};
        let mut w = Vec::new();
        set_warning(&mut w, WarnKind::Recording, Some("a".into()));
        set_warning(&mut w, WarnKind::Stalled, Some("15 s".into()));
        set_warning(&mut w, WarnKind::Recording, Some("b".into()));
        assert_eq!(w.len(), 2);
        assert_eq!(
            w.iter()
                .find(|x| x.kind == WarnKind::Recording)
                .unwrap()
                .detail,
            "b"
        );
        set_warning(&mut w, WarnKind::Recording, None);
        assert_eq!(
            w.iter().map(|x| x.kind).collect::<Vec<_>>(),
            [WarnKind::Stalled]
        );
    }

    #[test]
    fn a_fight_goes_on_until_the_idle_time_after_its_last_hit_that_keeps_it_going() {
        let mut f = mmk_meter::Fight::new(1, None);
        assert!(!super::in_combat(&f, 20.0, 100.0), "no hits yet");
        // A later hit that does not keep it going (another player's, in a field) counts for nothing here.
        (f.start, f.active, f.last) = (Some(100.0), 105.0, 115.0);
        assert!(super::in_combat(&f, 20.0, 124.9));
        assert!(!super::in_combat(&f, 20.0, 125.0));
    }

    fn flow(client_port: u32) -> v1::Flow {
        let ep = |ip, port| {
            Some(v1::Endpoint {
                addr: Some(v1::endpoint::Addr::V4(ip)),
                port,
            })
        };
        v1::Flow {
            server: ep(0x0a00_0001, 16000),
            client: ep(0x0a00_0002, client_port),
        }
    }

    /// A world written `age` seconds ago at `<root>/<dir>/world.pb`.
    fn keep(root: &std::path::Path, dir: &str, age: u64, flows: Vec<v1::Flow>, who: Option<u64>) {
        let w = v1::Resume {
            zone: Some(7),
            flows,
            self_identity: who.map(|c| v1::SelfIdentity {
                t: 0.0,
                character_id: c,
                realm: 3,
            }),
            ..Default::default()
        };
        keep_world(root, dir, age, &w);
    }

    fn keep_world(root: &std::path::Path, dir: &str, age: u64, w: &v1::Resume) {
        let d = root.join(dir);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("world.pb");
        std::fs::write(&p, w.encode_to_vec()).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(age))
            .unwrap();
    }

    #[test]
    fn a_world_without_the_account_takes_it_from_an_account_profile_on_the_same_connection() {
        let t = tempfile::tempdir().unwrap();
        // The run that did not know the account (the unknown profile) is the newest; the account's world is older.
        keep(t.path(), "tw-unknown", 10, vec![flow(50001)], None);
        keep(
            t.path(),
            "tw-abc",
            1000,
            vec![flow(50001)],
            Some(0xabc_0001),
        );
        let r = super::resume_of(t.path(), "tw", &crate::fs::Found::default()).unwrap();
        assert_eq!(
            r.self_identity.map(|s| (s.character_id, s.realm)),
            Some((0xabc_0001, 3))
        );
        // Its own state is the newest world's.
        assert_eq!(r.flows, vec![flow(50001)]);
    }

    #[test]
    fn the_account_of_another_connection_is_not_taken() {
        let t = tempfile::tempdir().unwrap();
        keep(t.path(), "tw-pending", 10, vec![flow(50001)], None);
        keep(
            t.path(),
            "tw-abc",
            1000,
            vec![flow(50002)],
            Some(0xabc_0001),
        );
        assert_eq!(
            super::resume_of(t.path(), "tw", &crate::fs::Found::default())
                .unwrap()
                .self_identity,
            None
        );
        // Nor from a profile that is not an account's, nor from one too old to resume.
        keep(
            t.path(),
            "tw-unknown",
            500,
            vec![flow(50001)],
            Some(0xdef_0000),
        );
        keep(
            t.path(),
            "tw-old",
            13 * 3600,
            vec![flow(50001)],
            Some(0x123_0000),
        );
        assert_eq!(
            super::resume_of(t.path(), "tw", &crate::fs::Found::default())
                .unwrap()
                .self_identity,
            None
        );
    }

    #[test]
    fn a_world_that_has_the_account_is_taken_as_it_is_and_an_old_one_is_not_resumed() {
        let t = tempfile::tempdir().unwrap();
        keep(t.path(), "tw-abc", 100, vec![flow(50001)], Some(0xabc_0001));
        keep(
            t.path(),
            "tw-def",
            1000,
            vec![flow(50001)],
            Some(0xdef_0000),
        );
        assert_eq!(
            super::resume_of(t.path(), "tw", &crate::fs::Found::default())
                .unwrap()
                .self_identity
                .map(|s| s.character_id),
            Some(0xabc_0001)
        );
        // Another service's worlds are not looked at.
        assert!(super::resume_of(t.path(), "jp", &crate::fs::Found::default()).is_none());
        let t = tempfile::tempdir().unwrap();
        keep(
            t.path(),
            "tw-abc",
            13 * 3600,
            vec![flow(50001)],
            Some(0xabc_0001),
        );
        assert!(super::resume_of(t.path(), "tw", &crate::fs::Found::default()).is_none());
    }

    /// With the real core (MMK_CORE_DLL) and a recording (MMK_TEST_PCAP) in which the player is identified at
    /// the start: a run begun on a connection that is already open, with only the world the last run left, knows
    /// whose game it is as soon as that connection is seen, when the newest world is one without the account.
    /// `cargo test -- --ignored resume_alone`
    #[test]
    #[ignore]
    fn resume_alone_tells_whose_game_it_is_on_a_connection_already_open() {
        use crate::mmk_core::Core;
        use v1::request::Kind;
        let (Some(dll), Some(pcap)) = (
            std::env::var_os("MMK_CORE_DLL"),
            std::env::var_os("MMK_TEST_PCAP"),
        ) else {
            return;
        };
        let mut files = crate::pcap::Files::new([std::path::PathBuf::from(pcap)]).unwrap();
        let mut packets = vec![];
        while let Some(p) = files.next_packet().unwrap() {
            packets.push(p);
        }
        let start = |resume: v1::Resume| {
            // SAFETY: the core the test was given.
            let core = unsafe { Core::load(std::path::Path::new(&dll)) }.unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            core.set_sink(Some(tx));
            core.ask(Kind::SetOptions(v1::SetOptions {
                tap: false,
                rewrite: vec![],
                raw: vec![],
            }))
            .unwrap();
            core.ask(Kind::Resume(resume)).unwrap();
            (core, rx)
        };
        let events = |rx: &std::sync::mpsc::Receiver<v1::Events>| {
            rx.try_iter()
                .flat_map(|b| b.events)
                .filter_map(|e| e.kind)
                .collect::<Vec<_>>()
        };
        // (Another key than the recording's own, to tell what the world said from what the game does.)
        const FAKE: u64 = 0x999_0001;
        // The next run's start, as the app makes it from what is on disk: the newest world is the unknown profile's,
        // without the account; the account's is older. `world` is what the last run left, `rest` the packets after it.
        let next = |world: &v1::Resume, with_account: bool| {
            let t = tempfile::tempdir().unwrap();
            let id = |c| {
                Some(v1::SelfIdentity {
                    t: 0.0,
                    character_id: c,
                    realm: 3,
                })
            };
            keep_world(
                t.path(),
                "tw-abc",
                1000,
                &v1::Resume {
                    self_identity: id(FAKE),
                    ..world.clone()
                },
            );
            keep_world(
                t.path(),
                "tw-unknown",
                10,
                &v1::Resume {
                    self_identity: None,
                    ..world.clone()
                },
            );
            let resume = super::resume_of(t.path(), "tw", &crate::fs::Found::default()).unwrap();
            assert!(
                resume.self_identity.is_some(),
                "the account is taken from the account's world"
            );
            if with_account {
                resume
            } else {
                v1::Resume {
                    self_identity: None,
                    ..resume
                }
            }
        };
        // Run 1: the recording from its start; every so often, the world as it would be left if the run ended there,
        // and the first packet after that tried: the connection in the world is the one it is on (a recording
        // has several; a run that ends on one and begins on another has nothing to take over).
        let (core, rx) = start(v1::Resume::default());
        let mut told = false;
        let mut at = None;
        for (i, (ts, data, first)) in packets.iter().enumerate() {
            core.feed(*ts, data.clone(), *first, 16000).unwrap();
            told |= events(&rx)
                .iter()
                .any(|k| matches!(k, v1::event::Kind::SelfIdentity(_)));
            if !told || i % 20 != 0 || i + 1 >= packets.len() {
                continue;
            }
            let Some(world) = core
                .resume_state()
                .filter(|w| w.self_identity.is_some() && !w.flows.is_empty())
            else {
                continue;
            };
            let (c2, rx2) = start(next(&world, true));
            c2.feed(packets[i + 1].0, packets[i + 1].1.clone(), true, 16000)
                .unwrap();
            let on = events(&rx2)
                .into_iter()
                .any(|k| matches!(k, v1::event::Kind::Joined(f) if world.flows.contains(&f)));
            if on {
                at = Some((i, world));
                break;
            }
        }
        let (at, world) = at.expect(
            "some point of the recording where the next packet is on the connection the world has",
        );
        let rest = &packets[at + 1..];
        let first_told = |r: v1::Resume| {
            let (core, rx) = start(r);
            for (i, (ts, data, _)) in rest.iter().take(3000).enumerate() {
                core.feed(*ts, data.clone(), i == 0, 16000).unwrap();
                if let Some(k) = events(&rx).into_iter().find_map(|k| match k {
                    v1::event::Kind::SelfIdentity(s) => Some(s.character_id),
                    _ => None,
                }) {
                    return Some((i, k));
                }
            }
            None
        };
        let with = first_told(next(&world, true));
        let control = first_told(next(&world, false));
        println!(
            "world left after packet {at}; with the account in the world: {with:?}; without it: {control:?}"
        );
        assert_eq!(
            with.map(|w| w.1),
            Some(FAKE),
            "what the world said is told first, before the game says anything"
        );
        assert!(
            control.is_none_or(|c| c.1 != FAKE),
            "without the account in the world nothing is told from it"
        );
    }
    /// The world is written with the store unlocked: what waits for the store (the app's commands) does not wait for
    /// the disk. It goes to the profile in use.
    #[test]
    fn the_world_is_written_with_the_store_unlocked() {
        use mmk_proto::{Message, v1};
        let tmp = tempfile::tempdir().unwrap();
        let store = std::sync::Arc::new(parking_lot::Mutex::new(crate::profile::Store::open(
            tmp.path().to_path_buf(),
            "tw",
            30,
            Default::default(),
        )));
        let locked = std::sync::Arc::new(parking_lot::Mutex::new(None));
        super::WRITING_WORLD.with(|f| {
            let (store, locked) = (store.clone(), locked.clone());
            *f.borrow_mut() = Some(Box::new(move || *locked.lock() = Some(store.is_locked())));
        });
        let w = v1::Resume {
            zone: Some(3),
            ..Default::default()
        };
        super::keep_world(&store, &w);
        super::WRITING_WORLD.with(|f| *f.borrow_mut() = None);
        assert_eq!(*locked.lock(), Some(false));
        let path = store.lock().world();
        let back = v1::Resume::decode(&std::fs::read(path).unwrap()[..]).unwrap();
        assert_eq!(back.zone, Some(3));
    }

    /// Saving the settings (the main thread) drops the fights older than the days kept without waiting for it: with
    /// the history busy, it returns, and the store is not held meanwhile. They are dropped once the history is free.
    #[test]
    fn saving_the_days_kept_does_not_wait_for_the_history() {
        let tmp = tempfile::tempdir().unwrap();
        let engine = super::Engine::new(
            20.0,
            crate::profile::Store::open(tmp.path().to_path_buf(), "tw", 30, Default::default()),
        );
        let c = crate::config::Config {
            history_days: 7,
            ..Default::default()
        };
        let history = engine.history();
        // A fight long gone (its packets' times are near 0): kept now, not once the days kept are applied.
        {
            let mut tracker = engine.tracker.lock();
            let hit = |seq, t| mmk_proto::v1::Event {
                kind: Some(mmk_proto::v1::event::Kind::Hit(mmk_proto::v1::Hit {
                    seq,
                    t,
                    src: 1,
                    dst: 9,
                    amount: 10,
                    ..Default::default()
                })),
            };
            tracker.facts(vec![hit(1, 1.0), hit(2, 2.0)]);
            tracker.finish().save(&history);
        }
        history.wait();
        assert_eq!(history.summaries(vec![]).len(), 1);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let busy = history.hold();
            s.spawn(|| {
                engine.apply(&c, tmp.path());
                tx.send(()).unwrap();
            });
            let returned = rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
            let store_free = engine
                .store()
                .try_lock_for(std::time::Duration::from_secs(2))
                .is_some();
            // Let go before checking: an apply that waited ends, and the test with it.
            drop(busy);
            assert!(returned, "saving the settings waited for the history");
            assert!(store_free, "the store was held while the history was busy");
        });
        let dropped = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            history.summaries(vec![]).is_empty()
        });
        assert!(dropped, "the fight older than the days kept is still there");
    }

    #[test]
    fn the_world_is_replaced_whole() {
        use mmk_proto::{Message, v1};
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("world.pb");
        let w = |zone| v1::Resume {
            zone: Some(zone),
            ..Default::default()
        };
        super::save_world(&path, &w(7));
        super::save_world(&path, &w(8));
        let back = v1::Resume::decode(&std::fs::read(&path).unwrap()[..]).unwrap();
        assert_eq!(back.zone, Some(8));
        assert!(!tmp.path().join("world.pb.tmp").exists());
    }

    #[test]
    fn local_stamp_format() {
        let s = super::local_stamp(1_796_358_512.0);
        assert_eq!(s.len(), 15);
        assert!(s.starts_with("2026120"), "{s}");
    }

    #[test]
    fn prune_by_count_and_days() {
        use super::{Keep, prune};
        use std::time::{Duration, SystemTime};
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        for (i, age_days) in [10u64, 8, 3, 1, 0].iter().enumerate() {
            let p = dir.join(format!("{i}.pcap"));
            let f = std::fs::File::create(&p).unwrap();
            f.set_modified(now - Duration::from_secs(age_days * 86_400 + 60))
                .unwrap();
        }
        std::fs::write(dir.join("note.txt"), "x").unwrap();
        let names = || {
            let mut v: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            v.sort();
            v
        };
        prune(&dir, Keep::Days(7), now);
        assert_eq!(names(), ["2.pcap", "3.pcap", "4.pcap", "note.txt"]);
        // Room for the next file: keeping 2 leaves 1.
        prune(&dir, Keep::Count(2), now);
        assert_eq!(names(), ["4.pcap", "note.txt"]);
    }
}
