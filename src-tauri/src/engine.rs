//! Capture/decode thread and the views it pushes to the UI.
//!
//! Latency/overhead design:
//! - Npcap runs in immediate mode with a kernel BPF filter on the server source port, so only
//!   the packets we decode are copied to user space, the moment they arrive.
//! - Decoding happens on the capture thread (no queues); only messages we use are decompressed.
//! - The UI gets an event only when numbers changed, so idle costs nothing; with `throttle` on,
//!   at most every `EMIT_MIN`, so a burst of hits is coalesced into one repaint.

use crate::decoder::{self, Decoder};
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
use tauri::AppHandle;

use crate::history::History;
use crate::profile::Store;
use crate::sysstat::{Sampler, Usage};
use crate::tracker::{News, Tracker};

/// Minimum spacing of meter events (10 Hz). Each is a snapshot of the fight (mostly the end of its
/// timelines, see `web`), so this bounds the work and garbage of the UI as well as how often it repaints.
const EMIT_MIN: Duration = Duration::from_millis(100);
const STATUS_EVERY: Duration = Duration::from_secs(1);

/// Finished fights kept in memory; older ones are read back from disk (`History`) when asked for.
const KEEP_IN_MEMORY: usize = 4;

/// Where packets come from.
#[derive(Clone, Debug)]
pub enum Source {
    /// A network adapter; `record`: also save the raw packets as a .pcap.
    Live { device: String, description: String, record: Option<Recording> },
    /// A recording played at `speed` times its pace, as if live (`MMK_REPLAY`, for measuring and
    /// testing; dev builds only, see the `dev` feature). A folder plays its recordings one after
    /// another, waiting at most `MAX_GAP_SECS` between them.
    #[cfg(feature = "dev")]
    Replay { path: PathBuf, speed: f64 },
}

/// Where live captures are saved, and how many are kept.
#[derive(Clone, Debug)]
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

#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: State,
    pub source: String,
    pub error: Option<String>,
    pub packets: u64,
    pub frames: u64,
    pub messages: u64,
    pub flows: usize,
    /// Packets the capture driver dropped, and stream holes skipped.
    pub dropped: u64,
    pub gaps: u64,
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
    /// Who-is-who kept from the last run, until the decoder has it.
    resume: Arc<Mutex<Option<v1::Resume>>>,
}

/// Older saved worlds are not resumed.
pub(crate) const WORLD_MAX_AGE: Duration = Duration::from_secs(12 * 3600);

/// Write `w` to `path` whole or not at all: a run killed while writing leaves the one before.
fn save_world(path: &std::path::Path, w: &v1::Resume) {
    if let Err(e) = crate::fs::write_atomic(path, &w.encode_to_vec()) {
        crate::log::warn(format_args!("world: {e}"));
    }
}

fn chart(step_ms: &AtomicU32, actors: &AtomicU32) -> (f64, usize) {
    (step_ms.load(Ordering::Relaxed) as f64 / 1000.0, actors.load(Ordering::Relaxed) as usize)
}

impl Engine {
    /// Take the settings that apply while running (at start, and when they are saved).
    pub fn apply(&self, c: &crate::config::Config) {
        {
            let mut tracker = self.tracker.lock();
            tracker.fights.idle = c.idle_secs;
            tracker.fights.record_fields = c.record_fields;
            tracker.ext.set_order(&c.extension_order);
        }
        self.throttle.store(c.throttle_ui, Ordering::Relaxed);
        self.step_ms.store(crate::config::step_ms(c.chart_step), Ordering::Relaxed);
        self.chart_actors.store(c.chart_actors, Ordering::Relaxed);
        self.store.lock().set_keep_days(c.history_days);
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
        tracker.progress = crate::progress::Book::new(crate::progress::load(&store.progress()));
        tracker.chat = crate::chat::ChatBook::load(store.dir());
        tracker.fights.keep = KEEP_IN_MEMORY;
        tracker.fights.number_from(store.first_id());
        tracker.fights.set_recording(true);
        // Who is who as any profile of the service kept it last: the connection it names tells whose it is again.
        let world = crate::profile::latest_world(store.root(), store.region());
        let fresh = world.as_ref().and_then(|w| std::fs::metadata(w).and_then(|m| m.modified()).ok()).is_some_and(|t| t.elapsed().is_ok_and(|a| a < WORLD_MAX_AGE));
        let resume = world.filter(|_| fresh).and_then(|w| std::fs::read(w).ok()).and_then(|b| v1::Resume::decode(&b[..]).ok());
        Self {
            store: Arc::new(Mutex::new(store)),
            resume: Arc::new(Mutex::new(resume)),
            tracker: Arc::new(Mutex::new(tracker)),
            throttle: Arc::new(AtomicBool::new(true)),
            step_ms: Arc::new(AtomicU32::new(1000)),
            chart_actors: Arc::new(AtomicU32::new(mmk_meter::view::TIMELINE_ACTORS as u32)),
            running: Mutex::new(None),
            status: Arc::new(Mutex::new(Status { state: State::Idle, ..Default::default() })),
        }
    }

    pub fn stop(&self) {
        if let Some((stop, h)) = self.running.lock().take() {
            stop.store(true, Ordering::Relaxed);
            let _ = h.join();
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
            let _ = h.join();
        }
        let history = self.history();
        history.finish_all(&self.tracker.lock().fights);
        // Not handed to the decoder (nothing captured this run): kept as it was.
        let w = self.resume.lock().take().or_else(|| decoder::get().and_then(|d| d.resume_state()));
        history.wait();
        let mut store = self.store.lock();
        if let Some(w) = w {
            save_world(&store.world(), &w);
        }
        // Whose game it was never known: kept as the unknown account's.
        store.finish();
    }

    pub fn is_running(&self) -> bool {
        self.running.lock().as_ref().is_some_and(|(_, h)| !h.is_finished())
    }

    /// Stop capturing and wait (for the game, or for its traffic); `note` says what for.
    pub fn wait_for_game(&self, app: &AppHandle, note: &str) {
        self.stop();
        let mut s = self.status.lock();
        *s = Status { state: State::Waiting, source: note.into(), ..Default::default() };
        crate::web::emit(app, "status", s.clone());
    }

    pub fn start(&self, app: AppHandle, source: Source, port: u16) {
        // Held from stopping the capture before until the new one is in: two starts at once (the game watch and
        // `dev_replay`, say) would otherwise both spawn, the second overwriting the first's handle and leaving it
        // running unseen, two threads capturing the same packets.
        let mut running = self.running.lock();
        if let Some((stop, h)) = running.take() {
            stop.store(true, Ordering::Relaxed);
            let _ = h.join();
            self.save_current();
        }
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = Ctx {
            app,
            stop: stop.clone(),
            tracker: self.tracker.clone(),
            store: self.store.clone(),
            throttle: self.throttle.clone(),
            step_ms: self.step_ms.clone(),
            chart_actors: self.chart_actors.clone(),
            status: self.status.clone(),
            port,
            resume: self.resume.clone(),
        };
        let h = std::thread::Builder::new().name("mmk-capture".into()).spawn(move || ctx.run(source)).expect("spawn capture thread");
        *running = Some((stop, h));
    }
}

struct Ctx {
    app: AppHandle,
    stop: Arc<AtomicBool>,
    tracker: Arc<Mutex<Tracker>>,
    store: Arc<Mutex<Store>>,
    throttle: Arc<AtomicBool>,
    step_ms: Arc<AtomicU32>,
    chart_actors: Arc<AtomicU32>,
    status: Arc<Mutex<Status>>,
    port: u16,
    resume: Arc<Mutex<Option<v1::Resume>>>,
}

/// Where packets come from: the decoder's own capture (and the recording made of it), or a recording played.
enum Packets {
    Live(Option<pcapfile::Writer<BufWriter<File>>>),
    #[cfg(feature = "dev")]
    Replay(Replay),
}

impl Packets {
    /// When a packet stamped `ts` reached us: its stamp, but for a replay, when it was let out.
    fn arrived(&self, ts: f64) -> f64 {
        match self {
            Packets::Live(_) => ts,
            #[cfg(feature = "dev")]
            Packets::Replay(r) => r.start.map_or(ts, |(unix, _)| if r.speed > 0.0 { unix + r.played(ts) / r.speed } else { unix_now() }),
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
    fn new(files: impl IntoIterator<Item = PathBuf>, speed: f64) -> Result<Replay, String> {
        Ok(Replay { files: pcapfile::Files::new(files)?, speed, start: None, first: 0.0, skipped: 0.0, last: 0.0, switched: false, next: None, data: vec![] })
    }

    fn next(&mut self) -> Result<Option<(f64, &[u8])>, String> {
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
        let due = at + Duration::from_secs_f64(if self.speed > 0.0 { (self.played(ts)).max(0.0) / self.speed } else { 0.0 });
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
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut old: Vec<(SystemTime, PathBuf)> =
        rd.filter_map(|e| e.ok()).filter(|e| e.path().extension().is_some_and(|x| x == "pcap")).map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH), e.path())).collect();
    old.sort();
    let doomed: Vec<&PathBuf> = match keep {
        Keep::Days(d) => {
            let cutoff = now - Duration::from_secs(d as u64 * 86_400);
            old.iter().filter(|(t, _)| *t < cutoff).map(|(_, p)| p).collect()
        }
        Keep::Count(n) => old.iter().take((old.len() + 1).saturating_sub(n)).map(|(_, p)| p).collect(),
    };
    for p in doomed {
        let _ = std::fs::remove_file(p);
    }
}

fn open_recording(rec: &Recording, linktype: u32) -> Option<pcapfile::Writer<BufWriter<File>>> {
    std::fs::create_dir_all(&rec.dir).ok()?;
    prune(&rec.dir, rec.keep, SystemTime::now());
    let name = local_stamp(unix_now());
    let f = File::create(rec.dir.join(format!("{name}.pcap"))).ok()?;
    pcapfile::Writer::new(BufWriter::new(f), linktype).ok()
}

fn local(unix: f64) -> windows_sys::Win32::Foundation::SYSTEMTIME {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let t = (unix * 1e7) as u64 + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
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
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond)
}

/// Local time as YYYY-MM-DD HH:MM:SS.mmm.
pub(crate) fn local_time(unix: f64) -> String {
    let l = local(unix);
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}", l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond, l.wMilliseconds)
}

/// Where to append one status line a second (`MMK_STATUS_LOG`, for tools/measure.ps1), read once.
fn status_log() -> Option<&'static PathBuf> {
    static PATH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| std::env::var_os("MMK_STATUS_LOG").map(PathBuf::from)).as_ref()
}

impl Ctx {
    fn set_error(&self, e: String) {
        crate::log::error(format_args!("capture: {e}"));
        let mut s = self.status.lock();
        s.state = State::Error;
        s.error = Some(e);
        crate::web::emit(&self.app, "status", s.clone());
    }

    fn run(self, source: Source) {
        let name = match &source {
            Source::Live { description, .. } => description.clone(),
            #[cfg(feature = "dev")]
            Source::Replay { path, .. } => format!("重播 {}", path.display()),
        };
        let Some(dec) = decoder::get() else { return self.set_error(decoder::MISSING.into()) };
        {
            let mut s = self.status.lock();
            *s = Status { state: State::Live, source: name.clone(), ..Default::default() };
        }
        crate::log::info(format_args!("capture: start on {name}"));
        // Who is who as the last run left it; a replay comes out the same every time: nothing taken over.
        let resume = self.resume.lock().take();
        #[cfg(feature = "dev")]
        let resume = if matches!(source, Source::Replay { .. }) { Some(v1::Resume::default()) } else { resume };
        if let Some(r) = resume {
            if let Err(e) = dec.ask(request::Kind::Resume(r)) {
                crate::log::warn(format_args!("capture: resume: {e}"));
            }
        }
        match source {
            Source::Live { device, record, .. } => {
                let out = record.as_ref().and_then(|rec| open_recording(rec, LINKTYPE_ETHERNET));
                self.pump(&dec, Packets::Live(out), Some(device))
            }
            #[cfg(feature = "dev")]
            Source::Replay { path, speed } => {
                // A folder: its recordings one after another, in name (= time) order.
                let files: Vec<PathBuf> = match std::fs::read_dir(&path) {
                    Ok(dir) => {
                        let mut f: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "pcap")).collect();
                        f.sort();
                        f
                    }
                    Err(_) => vec![path],
                };
                match Replay::new(files, speed) {
                    Ok(r) => self.pump(&dec, Packets::Replay(r), None),
                    Err(e) => self.set_error(e),
                }
            }
        }
    }

    /// Have the decoder capture on `device` (or be fed the replay's packets), and count what it reads until stopped.
    fn pump(&self, dec: &Decoder, mut src: Packets, device: Option<String>) {
        let tap = matches!(src, Packets::Live(Some(_)));
        let started = Tracker::connect(&self.tracker, dec, tap).and_then(|rx| {
            if let Some(d) = &device {
                dec.ask(request::Kind::StartCapture(v1::StartCapture { device: d.clone(), port: self.port as u32 }))?;
            }
            Ok(rx)
        });
        match started {
            Ok(rx) => self.count(dec, &mut src, &rx),
            Err(e) => self.set_error(e),
        }
        if device.is_some() {
            let _ = dec.ask(request::Kind::StopCapture(v1::StopCapture {}));
        }
        Tracker::disconnect(dec);
        if let Packets::Live(Some(w)) = &mut src {
            let _ = w.flush();
        }
    }

    fn count(&self, dec: &Decoder, src: &mut Packets, rx: &Receiver<v1::Events>) {
        let mut sampler = Sampler::new();
        let mut dirty = false;
        let mut history_dirty = true;
        let mut last_emit = Instant::now() - EMIT_MIN;
        let mut last_status = Instant::now();
        let (mut lat_sum, mut lat_n, mut lat_max) = (0.0f64, 0u32, 0.0f64);
        let mut core = v1::Status::default();
        #[cfg(feature = "dev")]
        let mut first = true;
        let mut last_flush = Instant::now();
        let mut stopping = false;
        loop {
            if self.stop.load(Ordering::Relaxed) && !stopping {
                // What the decoder still has comes in after it stops capturing.
                stopping = true;
                if matches!(src, Packets::Live(_)) {
                    let _ = dec.ask(request::Kind::StopCapture(v1::StopCapture {}));
                }
            }
            #[cfg(feature = "dev")]
            if let (Packets::Replay(r), false) = (&mut *src, stopping) {
                match r.next() {
                    Ok(Some((ts, data))) => {
                        if let Err(e) = dec.feed(ts, data.to_vec(), std::mem::take(&mut first), self.port) {
                            return self.set_error(e);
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
            let mut applied = self.tracker.lock().apply_at(got, &mut news, now);
            // Written once the tracker is unlocked: a slow disk does not hold up capturing.
            applied.save(&self.store.lock().history());
            // Whose game it is, told: the profile in use follows (once no fight is being recorded).
            let moved = {
                let mut tracker = self.tracker.lock();
                crate::profile::follow(&mut self.store.lock(), &mut tracker)
            };
            if moved {
                history_dirty = true;
                crate::profile_changed(&self.app);
            }
            let News { status, raw, ended } = news;
            if !applied.chat.is_empty() {
                let (region, dir) = {
                    let s = self.store.lock();
                    (s.region().to_string(), s.dir().to_path_buf())
                };
                for f in std::mem::take(&mut applied.chat) {
                    if let Err(e) = crate::chat::append(&dir, f.guild, f.name.as_deref(), &f.lines) {
                        crate::log::warn(format_args!("guild chat: {e}"));
                    }
                    let name = f.name.unwrap_or_default();
                    crate::web::emit(&self.app, "guild-chat", crate::chat::ChatHeard { region: region.clone(), guild: f.guild.to_string(), name, lines: f.lines });
                }
            }
            if !applied.published.is_empty() {
                crate::ext::emit(&self.app, std::mem::take(&mut applied.published));
            }
            if let Some(st) = status {
                core = st;
            }
            if let Packets::Live(Some(w)) = &mut *src {
                if raw.iter().any(|p| w.write(p.ts, &p.data).is_err()) {
                    *src = Packets::Live(None);
                }
            }
            if let Packets::Live(Some(w)) = &mut *src {
                if last_flush.elapsed() >= Duration::from_secs(1) {
                    last_flush = Instant::now();
                    if w.flush().is_err() {
                        *src = Packets::Live(None);
                    }
                }
            }
            // A fight dropped once idle comes with no packet.
            dirty |= applied.change.closed;
            history_dirty |= applied.history_changed();
            if let Some(ts) = applied.last_t {
                let c = applied.change;
                dirty |= c.updated;
                if let Some(w) = (c.world || c.closed || moved).then(|| dec.resume_state()).flatten() {
                    save_world(&self.store.lock().world(), &w);
                }
                if let Some(p) = applied.progress.take() {
                    crate::progress::save(&self.store.lock().progress(), &p);
                    crate::web::emit(&self.app, "progress", p);
                }
                if let Some(c) = applied.character.take() {
                    crate::web::emit(&self.app, "character", c);
                }
                // Kernel timestamp → now.
                let lat = (unix_now() - src.arrived(ts)) * 1000.0;
                lat_sum += lat;
                lat_n += 1;
                lat_max = lat_max.max(lat);
            }
            if let Some(e) = ended {
                return self.set_error(e);
            }
            if stopping {
                break;
            }
            let history = self.store.lock().history();
            history.tick();
            // The meter is made only for someone to show it (in the tray with no web clients, nobody does); it
            // waits until then. Saved fights played again are asked for by each viewer, not sent from here.
            let show = dirty && crate::web::meter_wanted();
            if (show || history_dirty) && (!self.throttle.load(Ordering::Relaxed) || last_emit.elapsed() >= EMIT_MIN) {
                let tracker = self.tracker.lock();
                let (step, actors) = chart(&self.step_ms, &self.chart_actors);
                let v = show.then(|| meter_view(&tracker.fights, &tracker.fights.current, step, actors));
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
                    (in_combat(&tracker.fights.current, tracker.fights.idle, unix_now()), tracker.fights.current.id, tracker.fights.idle)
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
                s.latency_avg_ms = if lat_n > 0 { lat_sum / lat_n as f64 } else { 0.0 };
                s.latency_max_ms = lat_max;
                s.usage = usage;
                let store = self.store.lock();
                s.profile = store.info();
                s.unidentified = !store.known() && core.flows > 0;
                drop(store);

                crate::web::emit(&self.app, "status", s.clone());
                if let Some(p) = status_log() {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                        let _ = writeln!(f, "{}", serde_json::to_string(&*s).unwrap_or_default());
                    }
                }
                (lat_sum, lat_n, lat_max) = (0.0, 0, 0.0);
            }
        }
        let mut s = self.status.lock();
        s.state = State::Idle;
        s.in_combat = false;
        crate::log::info(format_args!("capture: stopped ({} packets, {} dropped, {} gaps)", s.packets, s.dropped, s.gaps));
        crate::web::emit(&self.app, "status", s.clone());
    }
}

/// A fight is going on at `now`: `current` has hits, the last less than `idle` seconds ago (a fight is closed only
/// by the first hit after that, or a change of zone).
fn in_combat(current: &mmk_meter::Fight, idle: f64, now: f64) -> bool {
    !current.is_empty() && now - current.last < idle
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_fight_goes_on_until_the_idle_time_after_its_last_hit() {
        let mut f = mmk_meter::Fight::new(1, None);
        assert!(!super::in_combat(&f, 20.0, 100.0), "no hits yet");
        (f.start, f.last) = (Some(100.0), 105.0);
        assert!(super::in_combat(&f, 20.0, 124.9));
        assert!(!super::in_combat(&f, 20.0, 125.0));
    }

    #[test]
    fn the_world_is_replaced_whole() {
        use mmk_proto::{Message, v1};
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("world.pb");
        let w = |zone| v1::Resume { zone: Some(zone), ..Default::default() };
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
            f.set_modified(now - Duration::from_secs(age_days * 86_400 + 60)).unwrap();
        }
        std::fs::write(dir.join("note.txt"), "x").unwrap();
        let names = || {
            let mut v: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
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
