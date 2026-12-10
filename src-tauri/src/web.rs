//! The meter for other devices (a phone as a second screen): the same UI served over HTTP, read-only.
//!
//! Off unless turned on in the settings. Listens on every interface (LAN, Tailscale, ...).
//! `/api/<command>` answers the read-only commands and `/api/events` streams the UI events as
//! server-sent events; both, and `/icon/...` and `/ext/...`, need the access key: commands in `x-mmk-key`, and what a
//! page loads by address in the cookie `/api/session` sets for a page that gave it. Never in an address: the link that
//! opens the page has it (`?k=`), and the page moves it out of the address bar first thing (src/lib/web.ts).
//! `/health` says what is running (version, commit, capture state, whether a fight is going on) without the key,
//! to this PC only. Everything else is the app's own frontend, served from the binary.
//!
//! Meter updates go out at most every `WEB_EVERY`, at the window's own chart resolution so both draw
//! the same lines. To keep the work and traffic low, most carry only the last `TAIL_SECS` of each
//! timeline (`tailFrom` says where it starts), to web clients and to the window alike; the receiver
//! keeps the rest, and fetches the whole fight when it finds it is missing something. Every
//! `FULL_EVERY` updates, and on a new fight or chart resolution, the whole view goes. Updates are
//! numbered (`seq`) and a tail joins only onto the update right before it; a whole view fetched by
//! command carries the number of the last update it includes, so the next one joins onto it. In a
//! tail, `wholeActors` lists the actors sent whole (those without a timeline in the update before, and
//! those without one now); the others carry the end of their timelines.

use crate::App;
use crate::msg::Msg;
use axum::Extension;
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, State as AxState};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use mmk_meter::view::MeterView;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{broadcast, watch};

const WEB_EVERY: Duration = Duration::from_millis(250);
/// Both are also in src/types.ts (types_ts.rs), for the UI's test of the receiving end.
pub(crate) const TAIL_SECS: f64 = 3.0;
pub(crate) const FULL_EVERY: u32 = 40;
/// The app's own window. Events are sent to it by label, and it listens for its own label only
/// (src/lib/backend.ts), so windows added later do not get them. Note that a JS listener with no
/// target (`listen` from @tauri-apps/api/event) gets events sent to any window.
pub const MAIN_WINDOW: &str = "main";

/// UI events for web clients, and the server's state.
pub struct Hub {
    tx: broadcast::Sender<Arc<(String, String)>>,
    key: Mutex<String>,
    /// The admin key; empty while admin mode is off.
    admin_key: Mutex<String>,
    /// Bumped to end the event streams of a stopped server.
    generation: watch::Sender<u64>,
    running: Mutex<Option<Running>>,
    /// Newest meter view not yet sent to web clients.
    pending: Mutex<Option<MeterView>>,
    /// Meter updates sent to the window.
    window: Mutex<Feed>,
    /// Meter updates sent to web clients.
    web: Mutex<Feed>,
    /// HTTPS through Tailscale (src/tailscale.rs); None until first looked up.
    https: Mutex<Option<crate::tailscale::Https>>,
    /// Problems told and not over yet.
    standing: Standing,
}

struct Running {
    port: u16,
    task: tauri::async_runtime::JoinHandle<()>,
    ticker: tauri::async_runtime::JoinHandle<()>,
    /// Serving over https on the tailnet too (the setting).
    tailscale: bool,
    /// Looks up Tailscale's certificate now and then, while `tailscale` (the integration) is on.
    https: tauri::async_runtime::JoinHandle<()>,
    error: Arc<Mutex<Option<Msg>>>,
}

impl Hub {
    pub fn new() -> Self {
        Self {
            tx: broadcast::channel(64).0,
            key: Mutex::new(String::new()),
            admin_key: Mutex::new(String::new()),
            generation: watch::channel(0).0,
            running: Mutex::new(None),
            pending: Mutex::new(None),
            window: Mutex::new(Feed::default()),
            web: Mutex::new(Feed::default()),
            https: Mutex::new(None),
            standing: Standing::default(),
        }
    }
}

/// Problems told and not over yet, one of each kind (`where`), for a page that starts or comes back while they last
/// (the `problems` command); a page that listens all along hears `problem` and `problem-gone` as they come.
#[derive(Default)]
struct Standing(Mutex<Vec<Problem>>);

impl Standing {
    fn tell(&self, p: &Problem) {
        let mut s = self.0.lock();
        s.retain(|x| x.r#where != p.r#where);
        s.push(p.clone());
    }

    /// Whether one of `kind` was standing.
    fn over(&self, kind: &str) -> bool {
        let mut s = self.0.lock();
        let n = s.len();
        s.retain(|x| x.r#where != kind);
        s.len() < n
    }

    fn all(&self) -> Vec<Problem> {
        self.0.lock().clone()
    }
}

/// Tell the pages of `p`, and keep it for those that start or come back until [`problem_over`] its kind.
pub fn tell_problem(app: &AppHandle, p: Problem) {
    if let Some(hub) = app.try_state::<Hub>() {
        hub.standing.tell(&p);
    }
    emit(app, "problem", p);
}

/// The problem of kind `kind` (its `where`) is over: the pages drop it. Nothing is told when none was standing.
pub fn problem_over(app: &AppHandle, kind: &str) {
    if app
        .try_state::<Hub>()
        .is_some_and(|hub| hub.standing.over(kind))
    {
        emit(app, "problem-gone", kind);
    }
}

/// The problems told and not over yet ([`tell_problem`]).
pub fn standing_problems(app: &AppHandle) -> Vec<Problem> {
    app.try_state::<Hub>()
        .map(|hub| hub.standing.all())
        .unwrap_or_default()
}

/// A failure the user is to see (the status bar): `where` names its kind (the page keeps one of each, and drops it on
/// `problem-gone`), `message` is what is shown (the page puts it in its language). No paths: web clients get it too.
/// Told with [`tell_problem`] (or by [`crate::fs::Found`], for kept files), so that a page that starts or comes back
/// later gets those still standing.
#[derive(Clone, Debug, Serialize)]
pub struct Problem {
    pub r#where: String,
    pub message: crate::msg::Msg,
}

impl Problem {
    /// The kind of a problem told as `m`: its key (a text not ours is its own kind).
    pub fn kind(m: &crate::msg::Msg) -> String {
        match m {
            crate::msg::Msg::Key { key, .. } => key.clone(),
            crate::msg::Msg::Text(t) => t.clone(),
        }
    }
}

/// Send an event to the app's window and to web clients.
pub fn emit<S: Serialize + Clone>(app: &AppHandle, name: &str, payload: S) {
    if let Some(hub) = app.try_state::<Hub>()
        && hub.tx.receiver_count() > 0
        && let Ok(json) = serde_json::to_string(&payload)
    {
        let _ = hub.tx.send(Arc::new((name.to_string(), json)));
    }
    let _ = app.emit_to(MAIN_WINDOW, name, payload);
}

/// The event notices go out as: each web client gets them in its own language (`events`), the window in the app's.
const NOTICE: &str = "notify";

/// Notices to the app's window and to pages opened from other devices, as UI events (`notify`): the sink every run
/// has (notify.rs). Every notice goes, for the bell's list; each page pops up those of its channel (`Channel::App` in the
/// window, `Channel::Remote` elsewhere).
pub struct InApp(pub AppHandle);

impl crate::notify::Sink for InApp {
    fn channel(&self) -> crate::notify::Channel {
        crate::notify::Channel::App
    }

    fn deliver(
        &self,
        n: &crate::notify::Notice,
        _devices: &HashMap<String, crate::notify::Device>,
        _targets: Option<&[String]>,
    ) -> Result<(), crate::notify::Undelivered> {
        use crate::notify::Undelivered;
        let json = serde_json::to_string(n).map_err(Undelivered::whole)?;
        if let Some(hub) = self.0.try_state::<Hub>()
            && hub.tx.receiver_count() > 0
        {
            // None listening between the count and the send: no page to deliver to.
            let _ = hub.tx.send(Arc::new((NOTICE.to_string(), json.clone())));
        }
        let shown: serde_json::Value =
            serde_json::from_str(&crate::notice_for(&self.0, None, &json))
                .map_err(Undelivered::whole)?;
        self.0
            .emit_to(MAIN_WINDOW, NOTICE, shown)
            .map_err(Undelivered::whole)
    }
}

/// Send a meter view to the window now, and to web clients at their pace. Like web clients, the
/// window mostly gets the end of the timelines only.
pub fn emit_meter(app: &AppHandle, v: MeterView) {
    crate::overlay::meter(app, &v);
    let Some(hub) = app.try_state::<Hub>() else {
        let _ = app.emit_to(MAIN_WINDOW, "meter", v);
        return;
    };
    let web = hub.tx.receiver_count() > 0;
    // Closed to the tray: nothing to pack for the window.
    if !WINDOW.is_open() {
        if web {
            *hub.pending.lock() = Some(v);
        }
        return;
    }
    if web {
        *hub.pending.lock() = Some(v.clone());
    }
    let u = hub.window.lock().pack(v);
    let _ = app.emit_to(MAIN_WINDOW, "meter", u);
}

/// Which window is open, if any (it is closed, not hidden, while in the tray). Each window made gets a
/// number of its own, and only that window's closing clears it: an old window whose closing is heard
/// after a new one was made leaves the new one marked open.
struct OpenWindow {
    /// The open window's number; 0: none.
    current: AtomicU64,
    last: AtomicU64,
}

impl OpenWindow {
    const fn new() -> Self {
        Self {
            current: AtomicU64::new(0),
            last: AtomicU64::new(0),
        }
    }

    fn opened(&self) -> u64 {
        let n = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        self.current.store(n, Ordering::Relaxed);
        n
    }

    fn closed(&self, n: u64) {
        let _ = self
            .current
            .compare_exchange(n, 0, Ordering::Relaxed, Ordering::Relaxed);
    }

    fn is_open(&self) -> bool {
        self.current.load(Ordering::Relaxed) != 0
    }
}

static WINDOW: OpenWindow = OpenWindow::new();
/// Web clients following the events.
static WEB_CLIENTS: AtomicUsize = AtomicUsize::new(0);

/// Whether anyone shows meter views: the window or web clients. Cheap enough for every packet.
pub fn meter_wanted() -> bool {
    WINDOW.is_open() || WEB_CLIENTS.load(Ordering::Relaxed) > 0
}

/// The window is being made (again): its first meter update goes whole. Numbers go on from where they
/// were, so a view the new window fetches before that update still joins. Returns the window's number,
/// for `window_closed`.
pub fn window_opened(app: &AppHandle) -> u64 {
    if let Some(hub) = app.try_state::<Hub>() {
        let mut f = hub.window.lock();
        *f = Feed {
            seq: f.seq,
            ..Feed::default()
        };
    }
    WINDOW.opened()
}

/// Window `n` (from `window_opened`) was destroyed, or could not be made.
pub fn window_closed(n: u64) {
    WINDOW.closed(n);
}

/// Counts a web client while it follows the events.
struct Following;

impl Following {
    fn new() -> Self {
        WEB_CLIENTS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        WEB_CLIENTS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Web clients get the newest pending meter view every `WEB_EVERY`.
async fn tick(app: AppHandle) {
    let mut every = tokio::time::interval(WEB_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        every.tick().await;
        let hub = app.state::<Hub>();
        let Some(v) = hub.pending.lock().take() else {
            continue;
        };
        let u = hub.web.lock().pack(v);
        if let Ok(json) = serde_json::to_string(&u) {
            let _ = hub.tx.send(Arc::new(("meter".to_string(), json)));
        }
    }
}

/// Damage and (hits, critical hits) per point.
type Lines = (Vec<u64>, Vec<(u32, u32)>);

/// One stream of meter updates (to the window, or to web clients). The first of a fight or of a
/// chart resolution goes whole, and every `FULL_EVERY`th; the rest carry the end of the timelines.
/// What a tail leaves out must be as in the update before: whatever changed before the tail goes whole.
/// src/lib/__tests__/replay.test.ts has a copy of it (to play recorded views through): change both.
#[derive(Default)]
struct Feed {
    /// Fight and chart resolution of the last update.
    of: Option<(u32, f64)>,
    sent: u32,
    /// Number of the last update.
    seq: u64,
    /// The timelines of the last update, and of its actors that had one (with their skill uses).
    lines: Lines,
    actors: HashMap<u64, Sent>,
}

/// An actor as the last update had it.
type Sent = (Lines, Vec<(f64, u32)>);

impl Feed {
    /// `v` as the next update of the stream.
    fn pack(&mut self, mut v: MeterView) -> Update {
        // From the last `TAIL_SECS`, and never past the last point of the update before: hits land on
        // that point and the ones after it, so a receiver that has the update before misses nothing.
        let from = tail_start(&v).min(self.lines.0.len().saturating_sub(1));
        let whole = self.of != Some((v.id, v.step))
            || self.sent % FULL_EVERY == 0
            // Changed before the tail (who is on our side can change after the fact).
            || !kept(&self.lines.0, &v.timeline, from)
            || !kept(&self.lines.1, &v.hit_timeline, from);
        let tail_from = (!whole).then_some(from);
        self.of = Some((v.id, v.step));
        self.sent = if whole { 1 } else { self.sent.wrapping_add(1) };
        self.seq += 1;
        self.lines = (v.timeline.clone(), v.hit_timeline.clone());
        let before = std::mem::replace(
            &mut self.actors,
            v.actors
                .iter()
                .filter(|a| !a.timeline.is_empty())
                .map(|a| {
                    (
                        a.id,
                        (
                            (a.timeline.clone(), a.hit_timeline.clone()),
                            a.casts.clone(),
                        ),
                    )
                })
                .collect(),
        );
        let whole_actors = tail_from.map(|from| cut(&mut v, from, &before));
        Update {
            view: v,
            tail_from,
            whole_actors,
            seq: Some(self.seq),
            stream: stream_id(),
        }
    }
}

/// Whether `new`, cut at `from`, joins onto `old` to make itself: it only grew, and before `from` it
/// is `old` followed by empty points.
fn kept<T: PartialEq + Default>(old: &[T], new: &[T], from: usize) -> bool {
    let n = old.len().min(from);
    new.len() >= old.len()
        && new[..n] == old[..n]
        && new[n..from.min(new.len())]
            .iter()
            .all(|x| *x == T::default())
}

/// Which stream a whole view fetched by command is for.
#[derive(Clone, Copy)]
pub enum Stream {
    Window,
    Web,
}

/// A fight's whole view, fetched by command. `view` makes the view; if it is the live fight's, the view
/// carries the number of the last update of `stream`, which it includes all of.
pub fn whole(
    app: &AppHandle,
    stream: Stream,
    live: bool,
    view: impl FnOnce() -> MeterView,
) -> Update {
    // Read before the view is made: the update it names was made from an older view.
    let seq = live
        .then(|| app.try_state::<Hub>())
        .flatten()
        .map(|hub| match stream {
            Stream::Window => hub.window.lock().seq,
            Stream::Web => hub.web.lock().seq,
        });
    Update {
        view: view(),
        tail_from: None,
        whole_actors: None,
        seq,
        stream: stream_id(),
    }
}

/// Picked at random when the app starts: numbers (`seq`) and fight ids of an earlier run of the app
/// say nothing about this one's, so a receiver that sees another stream starts over.
fn stream_id() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| {
        let mut b = [0u8; 4];
        getrandom::fill(&mut b).expect("random");
        u32::from_le_bytes(b)
    })
}

/// A meter update, or a whole view fetched by command.
#[derive(Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(rename = "Tail"))]
#[serde(rename_all = "camelCase")]
pub struct Update {
    #[serde(flatten)]
    view: MeterView,
    /// Index of the first timeline point sent; none in a whole view.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    tail_from: Option<usize>,
    /// In a tail, the actors sent whole; the others carry their timelines from `tail_from` on.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    whole_actors: Option<Vec<u64>>,
    /// Number of the update in its stream, from 1; in a fetched view, that of the last update it
    /// includes. None for a fight no longer live.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    seq: Option<u64>,
    /// This run of the app's stream ([`stream_id`]).
    stream: u32,
}

/// First point of the last `TAIL_SECS` of the timelines.
fn tail_start(v: &MeterView) -> usize {
    v.timeline
        .len()
        .saturating_sub((TAIL_SECS / v.step.max(0.01)).ceil() as usize)
}

/// Keep only the timelines from point `from` on (and the skill uses from then), but whole those of
/// actors without a timeline, and of those whose timeline or skill uses before the cut are not the
/// ones in `before` (the update before's); returns the actors kept whole.
fn cut(v: &mut MeterView, from: usize, before: &HashMap<u64, Sent>) -> Vec<u64> {
    let at = from as f64 * v.step;
    fn keep<T>(a: &mut Vec<T>, from: usize) {
        a.drain(..from.min(a.len()));
    }
    keep(&mut v.timeline, from);
    keep(&mut v.hit_timeline, from);
    let mut whole = vec![];
    for a in v.actors.iter_mut() {
        let early = |c: &&(f64, u32)| c.0 < at;
        let joins = before.get(&a.id).is_some_and(|((tl, hits), casts)| {
            kept(tl, &a.timeline, from)
                && kept(hits, &a.hit_timeline, from)
                && casts.iter().filter(early).eq(a.casts.iter().filter(early))
        });
        if a.timeline.is_empty() || !joins {
            whole.push(a.id);
            continue;
        }
        keep(&mut a.timeline, from);
        keep(&mut a.hit_timeline, from);
        a.casts.retain(|c| c.0 >= at);
    }
    whole
}

/// A new random access key.
pub fn new_key() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("random key");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Start, restart or stop the server to match the settings.
pub fn apply(
    app: &AppHandle,
    enabled: bool,
    port: u16,
    key: &str,
    admin_key: &str,
    tailscale: bool,
) {
    let hub = app.state::<Hub>();
    *hub.key.lock() = key.to_string();
    *hub.admin_key.lock() = admin_key.to_string();
    let mut running = hub.running.lock();
    if running.as_ref().is_some_and(|r| {
        enabled && r.port == port && r.tailscale == tailscale && r.error.lock().is_none()
    }) {
        return;
    }
    if let Some(r) = running.take() {
        r.task.abort();
        r.ticker.abort();
        r.https.abort();
        hub.generation.send_modify(|g| *g += 1);
    }
    if !enabled {
        return;
    }
    let error = Arc::new(Mutex::new(None));
    let (a, e) = (app.clone(), error.clone());
    let task = tauri::async_runtime::spawn(async move {
        let listener = match tokio::net::TcpListener::bind(("0.0.0.0", port)).await {
            Ok(l) => l,
            Err(err) => {
                crate::log::warn(format_args!("web: port {port} not available: {err}"));
                *e.lock() = Some(Msg::with(
                    "err.web.portUnavailable",
                    &[("port", &port), ("err", &err)],
                ));
                return;
            }
        };
        crate::log::info(format_args!("web: listening on port {port}"));
        // Serves until stopped (the task is aborted): errors on a connection end that connection only.
        serve(listener, router(a.clone()), a).await;
    });
    let ticker = tauri::async_runtime::spawn(tick(app.clone()));
    *hub.https.lock() =
        (!tailscale).then(|| crate::tailscale::Https::Off(Msg::key("err.tailscale.disabled")));
    let https = tauri::async_runtime::spawn(follow_https(app.clone(), tailscale));
    *running = Some(Running {
        port,
        tailscale,
        task,
        ticker,
        https,
        error,
    });
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(rename = "WebAccess"))]
#[serde(rename_all = "camelCase")]
pub struct Access {
    running: bool,
    error: Option<Msg>,
    urls: Vec<AccessUrl>,
    /// Why there is no https link (on the tailnet), to show; None when there is one, or while looking.
    https_off: Option<Msg>,
}

#[derive(Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AccessUrl {
    /// Network interface name.
    name: String,
    url: String,
    /// QR code of `url`, as SVG.
    qr: String,
    /// The same address with the admin key, and its QR code; None while admin mode is off.
    admin_url: Option<String>,
    admin_qr: Option<String>,
}

/// The IPv4 interfaces other devices can reach this PC on, by name, Wi-Fi / Ethernet before virtual
/// adapters.
fn interfaces() -> Vec<(String, std::net::IpAddr)> {
    let mut found: Vec<(String, std::net::IpAddr)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| {
            !i.is_loopback() && i.ip().is_ipv4() && !i.ip().to_string().starts_with("169.254.")
        })
        .map(|i| {
            let ip = i.ip();
            (i.name, ip)
        })
        .collect();
    found.sort_by_key(|(name, _)| {
        name.to_lowercase().contains("vethernet") || name.to_lowercase().contains("virtual")
    });
    found
}

/// Addresses the server can be opened at, one per IPv4 interface.
pub fn access(app: &AppHandle) -> Access {
    let hub = app.state::<Hub>();
    let running = hub.running.lock();
    let Some(r) = running.as_ref() else {
        return Access {
            running: false,
            error: None,
            urls: vec![],
            https_off: None,
        };
    };
    let error = r.error.lock().clone();
    let key = hub.key.lock().clone();
    let admin_key = hub.admin_key.lock().clone();
    let https = hub.https.lock().clone();
    let domain = match &https {
        Some(crate::tailscale::Https::Ready { domain, .. }) => Some(domain.clone()),
        _ => None,
    };
    let urls = interfaces()
        .into_iter()
        .map(|(name, ip)| {
            // On the tailnet, at this PC's name there over https; elsewhere over http.
            let with = |key: &str| match &domain {
                Some(d) if crate::tailscale::is_tailnet_ip(&ip) => {
                    format!("https://{d}:{}/?k={key}", r.port)
                }
                _ => format!("http://{ip}:{}/?k={key}", r.port),
            };
            let qr = |url: &str| {
                qrcode::QrCode::new(url.as_bytes())
                    .map(|c| {
                        c.render::<qrcode::render::svg::Color>()
                            .min_dimensions(220, 220)
                            .quiet_zone(true)
                            .build()
                    })
                    .unwrap_or_default()
            };
            let url = with(&key);
            let admin_url = (!admin_key.is_empty()).then(|| with(&admin_key));
            AccessUrl {
                name,
                qr: qr(&url),
                admin_qr: admin_url.as_deref().map(qr),
                admin_url,
                url,
            }
        })
        .collect();
    let https_off = match https {
        Some(crate::tailscale::Https::Off(why)) => Some(why),
        _ => None,
    };
    Access {
        running: error.is_none(),
        error,
        urls,
        https_off,
    }
}

/// Where the server's page opens, key included.
pub struct Links {
    /// On this PC.
    pub local: String,
    /// On the network, at the first address `access` lists; None without one.
    pub lan: Option<String>,
    /// `lan` (else `local`) without the key, to show.
    pub shown: String,
}

/// Where the page opens; None while the server is off or could not start.
pub fn links(app: &AppHandle) -> Option<Links> {
    let hub = app.state::<Hub>();
    let running = hub.running.lock();
    let r = running.as_ref().filter(|r| r.error.lock().is_none())?;
    let key = hub.key.lock().clone();
    let base = |host: &str| format!("http://{host}:{}/", r.port);
    let lan_base = interfaces().first().map(|(_, ip)| base(&ip.to_string()));
    let local_base = base("localhost");
    Some(Links {
        local: format!("{local_base}?k={key}"),
        lan: lan_base.as_ref().map(|b| format!("{b}?k={key}")),
        shown: lan_base.unwrap_or(local_base),
    })
}

/// How long a certificate is used on after it was last fetched, while fetching fails. `tailscale cert` hands one
/// out with at least a third of its 90 days left (it renews it before), so 25 days is within its life.
const KEEP_CERT: Duration = Duration::from_secs(25 * 24 * 3600);
/// How often this PC's name on the tailnet is looked at (a local `tailscale status`, cheap).
const CHECK_NAME: Duration = Duration::from_secs(60);
/// How often the certificate is asked for while the name stays the same (`tailscale cert` renews it only when it nears its end).
const REFRESH_CERT: Duration = Duration::from_secs(12 * 3600);
/// How long to wait before asking for a certificate again after that failed.
const RETRY_CERT: Duration = Duration::from_secs(5 * 60);

/// Whether to ask Tailscale for a certificate now: when the name on the tailnet is not the one the certificate in
/// use is for (the PC moved to another tailnet), or when it is time to refresh; not again right after a failure.
/// `have` is the name of the certificate in use, `now` the name on the tailnet (None: not known right now).
fn should_fetch(
    have: Option<&str>,
    now: Option<&str>,
    since_fetch: Option<Duration>,
    since_try: Option<Duration>,
) -> bool {
    let Some(now) = now else { return false };
    if since_try.is_some_and(|t| t < RETRY_CERT) {
        return false;
    }
    have != Some(now) || since_fetch.is_none_or(|t| t >= REFRESH_CERT)
}

/// Keep Tailscale's certificate current, with no restart and no break in what is being served: new connections
/// take whatever certificate is in `hub.https` when they start. Looks at this PC's name on the tailnet once a
/// minute and gets a new certificate at once when it is not the name of the one in use (and every 12 hours,
/// `tailscale cert` renews it when it nears its end). When Tailscale cannot be asked (restarting, offline), the
/// last certificate goes on being used while it is good.
async fn follow_https(app: AppHandle, on: bool) {
    use crate::tailscale::Https;
    if !on {
        return;
    }
    let Ok(data) = crate::dev::data_dir(&app) else {
        return;
    };
    let dir = data.join("tailscale");
    let (mut last_fetch, mut last_try): (Option<std::time::Instant>, Option<std::time::Instant>) =
        (None, None);
    loop {
        let name = tauri::async_runtime::spawn_blocking(crate::tailscale::current_domain)
            .await
            .unwrap_or_else(|e| Err(Msg::text(e)));
        let have = match app.state::<Hub>().https.lock().as_ref() {
            Some(Https::Ready { domain, .. }) => Some(domain.clone()),
            _ => None,
        };
        let known = name.as_ref().ok().map(String::as_str);
        if should_fetch(
            have.as_deref(),
            known,
            last_fetch.map(|t| t.elapsed()),
            last_try.map(|t| t.elapsed()),
        ) {
            last_try = Some(std::time::Instant::now());
            let (d, n) = (dir.clone(), known.unwrap_or_default().to_string());
            if let Ok(h) =
                tauri::async_runtime::spawn_blocking(move || crate::tailscale::https_for(&d, &n))
                    .await
            {
                let hub = app.state::<Hub>();
                let mut https = hub.https.lock();
                match h {
                    Https::Ready { .. } => {
                        if have.as_deref() != known {
                            crate::log::info(format_args!(
                                "web: https: certificate for {} now",
                                known.unwrap_or_default()
                            ));
                        }
                        last_fetch = Some(std::time::Instant::now());
                        *https = Some(h);
                    }
                    Https::Off(why) => {
                        // The certificate in use is still good for its own name, as long as that is still this PC's name.
                        let keep = have.is_some()
                            && have.as_deref() == known
                            && last_fetch.is_some_and(|t| t.elapsed() < KEEP_CERT);
                        crate::log::warn(format_args!(
                            "web: https: {why}{}",
                            if keep {
                                " (the last certificate is used on)"
                            } else {
                                ""
                            }
                        ));
                        if !keep {
                            *https = Some(Https::Off(why));
                        }
                    }
                }
            }
        } else if let Err(why) = &name {
            // Tailscale does not answer, or this PC is not on a tailnet with HTTPS: the certificate in use goes on
            // for a while, then goes.
            let hub = app.state::<Hub>();
            let mut https = hub.https.lock();
            let keep = matches!(*https, Some(Https::Ready { .. }))
                && last_fetch.is_some_and(|t| t.elapsed() < KEEP_CERT);
            if !keep && !matches!(*https, Some(Https::Off(ref w)) if w == why) {
                crate::log::warn(format_args!("web: https: {why}"));
                *https = Some(Https::Off(why.clone()));
            }
        }
        tokio::time::sleep(CHECK_NAME).await;
    }
}

/// The https origin of this server on the tailnet, when it has Tailscale's certificate.
pub fn https_origin(app: &AppHandle) -> Option<String> {
    let hub = app.state::<Hub>();
    let port = hub.running.lock().as_ref()?.port;
    match hub.https.lock().as_ref()? {
        crate::tailscale::Https::Ready { domain, .. } => Some(format!("https://{domain}:{port}")),
        crate::tailscale::Https::Off(_) => None,
    }
}

/// Serve http and https on one port: a connection that starts with a TLS handshake is https (with Tailscale's
/// certificate, when there is one), any other is http.
async fn serve(listener: tokio::net::TcpListener, router: Router, app: AppHandle) {
    // Names the key's cookie; one not known still names one cookie for this server (logged).
    let port = match listener.local_addr() {
        Ok(a) => a.port(),
        Err(e) => {
            crate::log::warn(format_args!("web: the port listened on is not known: {e}"));
            0
        }
    };
    loop {
        let stream = match listener.accept().await {
            Ok((s, peer)) => (s, peer),
            // Out of sockets or the like, for a moment: keep going.
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let (stream, peer) = stream;
        let (router, app) = (router.clone().layer(Extension(Peer(peer))), app.clone());
        tauri::async_runtime::spawn(async move {
            let mut first = [0u8; 1];
            let Ok(Ok(1)) =
                tokio::time::timeout(Duration::from_secs(30), stream.peek(&mut first)).await
            else {
                return;
            };
            if first[0] != 0x16 {
                return serve_connection(
                    stream,
                    router.layer(Extension(Conn { tls: false, port })),
                )
                .await;
            }
            let config = match app.state::<Hub>().https.lock().as_ref() {
                Some(crate::tailscale::Https::Ready { config, .. }) => config.clone(),
                _ => return,
            };
            let accept = tokio_rustls::TlsAcceptor::from(config).accept(stream);
            if let Ok(Ok(s)) = tokio::time::timeout(Duration::from_secs(10), accept).await {
                serve_connection(s, router.layer(Extension(Conn { tls: true, port }))).await;
            }
        });
    }
}

async fn serve_connection<
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
>(
    stream: S,
    router: Router,
) {
    let service = hyper_util::service::TowerToHyperService::new(router);
    let _ = hyper::server::conn::http1::Builder::new()
        .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
        .await;
}

fn router(app: AppHandle) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/events", get(events))
        .route("/api/session", post(session))
        .route("/api/{cmd}", post(call))
        .route("/icon/{kind}/{name}", get(icon))
        .route("/ext/{id}/{*path}", get(ext_file))
        .fallback(get(asset))
        .with_state(app)
}

/// What the key of a request lets it do.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    None,
    /// The view key: look only.
    View,
    /// The admin key: also change the app's settings.
    Admin,
}

/// `given` is `key` (compared in constant time); an empty key matches nothing.
fn same_key(given: &str, key: &str) -> bool {
    !key.is_empty()
        && given.len() == key.len()
        && given
            .bytes()
            .zip(key.bytes())
            .fold(0u8, |a, (x, y)| a | (x ^ y))
            == 0
}

/// The cookie `/api/session` sets: the key, for what a page loads by address. A browser keeps cookies by host, not
/// by port, so its name has the port: an MMK on another port of the same PC (a test copy) keeps its own.
fn cookie_name(port: u16) -> String {
    format!("mmk_key_{port}")
}
/// How long the cookie is kept (400 days, the most browsers keep one); each page opened sets it again.
const COOKIE_SECS: u64 = 400 * 24 * 3600;

/// How a request may carry the key. Never in its address: an address ends up in logs, a browser's history and a copied
/// link.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Carried {
    /// `x-mmk-key` only: commands, which a page sends itself. A cookie is not taken for them, so a page of another
    /// site (another port of this PC is the same site to a browser) cannot send one with ours.
    Header,
    /// `x-mmk-key`, or the cookie of the server on `port`: what a page loads by address (events, icons, an extension's
    /// files), which carries no header.
    HeaderOrCookie { port: u16 },
}

/// The value of cookie `name` in a request's `Cookie` headers.
fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|pair| {
            let (k, v) = pair.trim().split_once('=')?;
            (k == name).then_some(v)
        })
}

/// The key a request gives, as `carried` allows.
fn given_key(headers: &HeaderMap, carried: Carried) -> &str {
    let header = headers.get("x-mmk-key").and_then(|v| v.to_str().ok());
    match carried {
        Carried::Header => header,
        Carried::HeaderOrCookie { port } => header.or_else(|| {
            cookie_sent_by_us(headers)
                .then(|| cookie(headers, &cookie_name(port)))
                .flatten()
        }),
    }
    .unwrap_or("")
}

/// Whether a request's cookie can be taken as sent by our own pages: not one a page of another site, or of another
/// port of this PC, made the browser send. `SameSite=Strict` should already keep the cookie off those, but WebKit on
/// Windows was measured sending it cross-site anyway; what every engine measured sends is the request's
/// `Sec-Fetch-Site`, so that decides: `same-origin`, or `none` (an address typed or opened by the user). A browser
/// that sends no `Sec-Fetch-Site` (older than about 2023) is left to `SameSite`.
fn cookie_sent_by_us(headers: &HeaderMap) -> bool {
    match headers.get("sec-fetch-site").map(|v| v.to_str()) {
        None => true,
        Some(Ok(site)) => matches!(site, "same-origin" | "none"),
        Some(Err(_)) => false,
    }
}

/// What `given` lets a request do.
fn role_of(given: &str, view: &str, admin: &str) -> Role {
    // Checked both, so the time taken does not say which key was near.
    match (same_key(given, admin), same_key(given, view)) {
        (true, _) => Role::Admin,
        (_, true) => Role::View,
        _ => Role::None,
    }
}

fn role(app: &AppHandle, headers: &HeaderMap, carried: Carried) -> Role {
    let hub = app.state::<Hub>();
    let (view, admin) = (hub.key.lock().clone(), hub.admin_key.lock().clone());
    role_of(given_key(headers, carried), &view, &admin)
}

fn authorized(app: &AppHandle, headers: &HeaderMap, conn: Conn) -> bool {
    role(app, headers, Carried::HeaderOrCookie { port: conn.port }) != Role::None
}

/// A connection, on each of its requests: whether it came over https (the tailnet's; a cookie set over it is
/// `Secure`), and the port it came to.
#[derive(Clone, Copy)]
struct Conn {
    tls: bool,
    port: u16,
}

/// The cookie that lets what a page loads by address in, for a request that gave a key in `x-mmk-key`.
fn session_cookie(key: &str, conn: Conn) -> String {
    let (name, secure) = (
        cookie_name(conn.port),
        if conn.tls { "; Secure" } else { "" },
    );
    format!("{name}={key}; Path=/; Max-Age={COOKIE_SECS}; HttpOnly; SameSite=Strict{secure}")
}

/// A page opened with a key: answers with the cookie its events, icons and extension pages are loaded with.
async fn session(
    AxState(app): AxState<AppHandle>,
    Extension(conn): Extension<Conn>,
    headers: HeaderMap,
) -> Response {
    if role(&app, &headers, Carried::Header) == Role::None {
        return denied();
    }
    let key = given_key(&headers, Carried::Header);
    (
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session_cookie(key, conn))],
    )
        .into_response()
}

/// Where a connection comes from, on each of its requests.
#[derive(Clone, Copy)]
struct Peer(std::net::SocketAddr);

/// What `/health` answers.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Health {
    version: &'static str,
    commit: &'static str,
    pid: u32,
    #[serde(flatten)]
    status: crate::engine::Status,
}

/// `/health` answers this PC only (it needs no key).
fn local(peer: std::net::IpAddr) -> bool {
    peer.to_canonical().is_loopback()
}

/// What is running, for other programs on this PC (a check before a restart, say): read-only, no key.
async fn health(
    AxState(app): AxState<AppHandle>,
    Extension(Peer(peer)): Extension<Peer>,
) -> Response {
    if !local(peer.ip()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let h = Health {
        version: env!("CARGO_PKG_VERSION"),
        commit: crate::COMMIT,
        pid: std::process::id(),
        status: crate::status(app.state::<App>()),
    };
    match serde_json::to_string(&h) {
        Ok(json) => (
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            json,
        )
            .into_response(),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &Msg::text(e)),
    }
}

/// An answer that says why not: the status, and the `Msg` as JSON (the UI reads it with `host()`).
fn refuse(status: StatusCode, msg: &Msg) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        serde_json::to_string(msg).unwrap_or_default(),
    )
        .into_response()
}

fn denied() -> Response {
    refuse(StatusCode::UNAUTHORIZED, &Msg::key("err.web.keyNeeded"))
}

async fn events(
    AxState(app): AxState<AppHandle>,
    Extension(conn): Extension<Conn>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !authorized(&app, &headers, conn) {
        return denied();
    }
    let hub = app.state::<Hub>();
    let rx = hub.tx.subscribe();
    let mut gen_rx = hub.generation.subscribe();
    gen_rx.mark_unchanged();
    // The device (the id it keeps for itself, `d=`): notices go to it in its language.
    let device = q.get("d").cloned();
    let who = (app.clone(), device);
    let stream = futures_util::stream::unfold(
        (rx, gen_rx, Following::new(), who),
        |(mut rx, mut gen_rx, f, who)| async move {
            loop {
                tokio::select! {
                    m = rx.recv() => match m {
                        Ok(m) => {
                            let ev = if m.0 == NOTICE {
                                Event::default().event(NOTICE).data(crate::notice_for(&who.0, who.1.as_deref(), &m.1))
                            } else {
                                Event::default().event(&m.0).data(&m.1)
                            };
                            return Some((Ok::<_, Infallible>(ev), (rx, gen_rx, f, who)));
                        }
                        // Too slow: skip to the newest events.
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => return None,
                    },
                    _ = gen_rx.changed() => return None,
                }
            }
        },
    );
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// A command, for a page opened from another device: those `COMMANDS` has an answer for viewers for.
async fn call(
    AxState(app): AxState<AppHandle>,
    Path(cmd): Path<String>,
    headers: HeaderMap,
    body: String,
) -> Response {
    use crate::commands::{Args, Refused};
    let who = role(&app, &headers, Carried::Header);
    if who == Role::None {
        return denied();
    }
    let Some(command) = crate::commands::find(&cmd) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(web) = command.web else {
        return refuse(StatusCode::FORBIDDEN, &Msg::key("err.web.readOnly"));
    };
    let answer = match Args::parse(&body) {
        Ok(args) => web(app, args.with_admin(who == Role::Admin)).await,
        Err(e) => Err(e),
    };
    match answer {
        Ok(json) => ([(header::CONTENT_TYPE, "application/json")], json).into_response(),
        Err(Refused::Args(e)) => refuse(StatusCode::BAD_REQUEST, &e),
        Err(Refused::NotFound(e)) => refuse(StatusCode::NOT_FOUND, &e),
        Err(Refused::Forbidden(e)) => refuse(StatusCode::FORBIDDEN, &e),
        Err(Refused::Failed(e)) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

async fn icon(
    AxState(app): AxState<AppHandle>,
    Path((kind, name)): Path<(String, String)>,
    Extension(conn): Extension<Conn>,
    headers: HeaderMap,
) -> Response {
    if !authorized(&app, &headers, conn) {
        return denied();
    }
    match crate::game::icon_bytes(&format!("{kind}/{name}")) {
        Some(b) => (
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, "max-age=86400"),
            ],
            b,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A file of an extension's page (ext.rs); like the API, it needs the key.
async fn ext_file(
    AxState(app): AxState<AppHandle>,
    Path((id, path)): Path<(String, String)>,
    Extension(conn): Extension<Conn>,
    headers: HeaderMap,
) -> Response {
    if !authorized(&app, &headers, conn) {
        return denied();
    }
    match crate::ext::file(&app, &format!("/{id}/{path}")) {
        Some((b, mime)) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            b,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// As the app window's (tauri.conf.json `app.security.csp`), so what works in one works in the other;
/// the window also connects to Tauri's own IPC (`ipc:`), which a browser here has no use for;
/// icons come from `/icon/` here rather than `icon:`.
const CSP: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self'; img-src 'self'; connect-src 'self'";

async fn asset(AxState(app): AxState<AppHandle>, uri: Uri) -> Response {
    let path = uri.path().to_string();
    let found = app
        .asset_resolver()
        .get(path.clone())
        .or_else(|| app.asset_resolver().get("index.html".into()));
    match found {
        Some(a) => {
            let mut r = Response::new(Body::from(a.bytes));
            let h = r.headers_mut();
            if let Ok(v) = HeaderValue::from_str(&a.mime_type) {
                h.insert(header::CONTENT_TYPE, v);
            }
            // An http page may check whether the https one can be reached (src/lib/web.ts), at that origin alone.
            let csp = match https_origin(&app) {
                Some(o) => HeaderValue::from_str(
                    &CSP.replace("connect-src 'self'", &format!("connect-src 'self' {o}")),
                )
                .ok(),
                None => None,
            };
            h.insert(
                header::CONTENT_SECURITY_POLICY,
                csp.unwrap_or(HeaderValue::from_static(CSP)),
            );
            // Hashed file names can be kept; the page itself is checked each time.
            let cache = if path.starts_with("/assets/") {
                "max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
            r
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fetches_a_certificate_when_the_name_changes() {
        let h = Duration::from_secs(3600);
        // First time.
        assert!(should_fetch(None, Some("pc-one"), None, None));
        // Same name, fresh: no.
        assert!(!should_fetch(
            Some("pc-one"),
            Some("pc-one"),
            Some(h),
            Some(h)
        ));
        // Same name, due.
        assert!(should_fetch(
            Some("pc-one"),
            Some("pc-one"),
            Some(REFRESH_CERT),
            Some(REFRESH_CERT)
        ));
        // Another tailnet: at once, even right after a fetch...
        assert!(should_fetch(
            Some("pc-one"),
            Some("pc-two"),
            Some(h),
            Some(h)
        ));
        // ...but not again within the retry time after a failure.
        assert!(!should_fetch(
            Some("pc-one"),
            Some("pc-two"),
            Some(h),
            Some(Duration::from_secs(10))
        ));
        // Tailscale not answering: nothing to ask for.
        assert!(!should_fetch(Some("pc-one"), None, None, None));
    }

    use super::*;

    fn view(id: u32, step: f64, points: u64) -> MeterView {
        let tl: Vec<u64> = (1..=points).collect();
        let hits: Vec<(u32, u32)> = (1..=points).map(|i| (i as u32, 0)).collect();
        // Apart from the view's own: the macro stops at the depth of one literal this size.
        let actor = serde_json::json!({
            "id": 7, "name": null, "kind": "player", "job": null, "npc": null, "companion": null, "pet": null,
            "total": 0, "hits": 0, "crits": 0, "powerful": 0, "rapid": 0, "double": 0, "maxHit": 0,
            "dps": 0.0, "share": 1.0, "active": 0.0,
            "skills": [], "targets": [], "timeline": tl, "hitTimeline": hits,
            "casts": [[0.5, 1], [1.9, 2], [2.0, 3], [4.5, 4]],
            "skillsLeftOut": 0, "targetsLeftOut": 0, "castsLeftOut": 0,
        });
        serde_json::from_value(serde_json::json!({
            "id": id, "start": 0.0, "duration": points as f64 * step, "total": 0, "hits": 0, "crits": 0,
            "dps": 0.0, "actorCount": 1, "step": step, "timeline": tl, "hitTimeline": hits, "zone": null,
            "breaks": [], "breaksLeftOut": 0, "personalOnly": false,
            "actors": [actor],
        }))
        .unwrap()
    }

    #[test]
    fn a_standing_problem_is_kept_once_of_each_kind_until_over() {
        let s = Standing::default();
        let p = |w: &str, m: &str| Problem {
            r#where: w.into(),
            message: Msg::text(m),
        };
        s.tell(&p("startLive", "no driver"));
        s.tell(&p("diskFull", "full"));
        // Told again: the newest, still one.
        s.tell(&p("startLive", "no adapter"));
        let kinds = |s: &Standing| {
            s.all()
                .into_iter()
                .map(|p| (p.r#where, Problem::kind(&p.message)))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds(&s),
            [
                ("diskFull".into(), "full".into()),
                ("startLive".into(), "no adapter".into())
            ]
        );
        assert!(s.over("startLive"));
        // Not standing (any more): nothing to tell.
        assert!(!s.over("startLive"));
        assert_eq!(kinds(&s).len(), 1);
    }

    #[test]
    fn a_key_must_match_whole_and_an_empty_one_matches_nothing() {
        assert!(same_key("abc", "abc"));
        assert!(!same_key("abd", "abc") && !same_key("ab", "abc") && !same_key("abcd", "abc"));
        // Admin mode off: no admin key, so a request with no key (or any) is not an admin.
        assert!(!same_key("", "") && !same_key("abc", ""));
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(*k, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn a_cookie_is_found_by_its_whole_name_among_others() {
        let h = headers(&[
            ("cookie", "a=1; mmk_key_old=x"),
            ("cookie", " b=2 ;mmk_key=abc; c=3"),
        ]);
        assert_eq!(cookie(&h, "mmk_key"), Some("abc"));
        assert_eq!(cookie(&h, "b"), Some("2"));
        assert_eq!(cookie(&h, "mmk"), None);
        assert_eq!(cookie(&headers(&[]), "mmk_key"), None);
    }

    #[test]
    fn commands_take_the_key_from_the_header_only_and_what_is_loaded_by_address_from_the_cookie_too()
     {
        let both = headers(&[
            ("x-mmk-key", "h"),
            ("cookie", "mmk_key_16800=c; mmk_key_16801=d"),
        ]);
        assert_eq!(given_key(&both, Carried::Header), "h");
        assert_eq!(
            given_key(&both, Carried::HeaderOrCookie { port: 16800 }),
            "h"
        );
        let cookie_only = headers(&[("cookie", "mmk_key_16800=c; mmk_key_16801=d")]);
        assert_eq!(given_key(&cookie_only, Carried::Header), "");
        assert_eq!(
            given_key(&cookie_only, Carried::HeaderOrCookie { port: 16800 }),
            "c"
        );
        assert_eq!(
            role_of(given_key(&cookie_only, Carried::Header), "c", "a"),
            Role::None
        );
        assert_eq!(
            role_of(
                given_key(&cookie_only, Carried::HeaderOrCookie { port: 16800 }),
                "c",
                "a"
            ),
            Role::View
        );
        // Another MMK on this PC (another port) has its own.
        assert_eq!(
            given_key(&cookie_only, Carried::HeaderOrCookie { port: 16801 }),
            "d"
        );
        assert_eq!(
            given_key(&cookie_only, Carried::HeaderOrCookie { port: 16802 }),
            ""
        );
    }

    #[test]
    fn the_cookie_is_not_taken_from_a_request_another_site_made() {
        let from = |site: &str| headers(&[("cookie", "mmk_key_16800=c"), ("sec-fetch-site", site)]);
        let by_cookie = Carried::HeaderOrCookie { port: 16800 };
        assert_eq!(given_key(&from("same-origin"), by_cookie), "c");
        assert_eq!(given_key(&from("none"), by_cookie), "c");
        assert_eq!(given_key(&from("cross-site"), by_cookie), "");
        // Another port of this PC is the same site to a browser, not the same origin.
        assert_eq!(given_key(&from("same-site"), by_cookie), "");
        assert_eq!(given_key(&from("anything else"), by_cookie), "");
        // No Sec-Fetch-Site (an older browser): the cookie, as SameSite left it.
        assert_eq!(
            given_key(&headers(&[("cookie", "mmk_key_16800=c")]), by_cookie),
            "c"
        );
        // The header is the page's own: taken whatever the site.
        let header = headers(&[("x-mmk-key", "h"), ("sec-fetch-site", "cross-site")]);
        assert_eq!(given_key(&header, by_cookie), "h");
    }

    #[test]
    fn the_admin_key_wins_and_a_wrong_or_empty_one_is_nothing() {
        assert_eq!(role_of("a", "v", "a"), Role::Admin);
        assert_eq!(role_of("v", "v", "a"), Role::View);
        assert_eq!(role_of("x", "v", "a"), Role::None);
        // Admin mode off: no admin key.
        assert_eq!(role_of("", "v", ""), Role::None);
    }

    #[test]
    fn the_cookie_is_for_the_server_only_and_secure_over_https() {
        let c = session_cookie(
            "k1",
            Conn {
                tls: false,
                port: 16800,
            },
        );
        assert_eq!(
            c,
            format!("mmk_key_16800=k1; Path=/; Max-Age={COOKIE_SECS}; HttpOnly; SameSite=Strict")
        );
        assert_eq!(
            session_cookie(
                "k1",
                Conn {
                    tls: true,
                    port: 16800
                }
            ),
            format!("{c}; Secure")
        );
    }
    #[test]
    fn health_is_for_this_pc_only() {
        let ip = |s: &str| s.parse::<std::net::IpAddr>().unwrap();
        assert!(local(ip("127.0.0.1")) && local(ip("::1")) && local(ip("::ffff:127.0.0.1")));
        assert!(!local(ip("192.168.1.5")) && !local(ip("100.64.0.1")) && !local(ip("0.0.0.0")));
    }

    #[test]
    fn only_the_open_windows_closing_clears_it() {
        let w = OpenWindow::new();
        assert!(!w.is_open());
        let first = w.opened();
        let second = w.opened();
        assert!(w.is_open());
        // The first window's closing, heard after the second was made.
        w.closed(first);
        assert!(w.is_open());
        w.closed(second);
        assert!(!w.is_open());
        // Again: a closing heard twice changes nothing.
        let third = w.opened();
        w.closed(second);
        assert!(w.is_open());
        w.closed(third);
        assert!(!w.is_open());
    }

    #[test]
    fn whole_views_start_a_fight_and_a_resolution_and_come_every_full_every() {
        let mut f = Feed::default();
        let whole = |u: &Update| u.tail_from.is_none();
        assert!(whole(&f.pack(view(1, 0.5, 10))));
        for _ in 1..FULL_EVERY {
            assert!(!whole(&f.pack(view(1, 0.5, 10))));
        }
        assert!(whole(&f.pack(view(1, 0.5, 10))));
        assert!(!whole(&f.pack(view(1, 0.5, 10))));
        assert!(whole(&f.pack(view(2, 0.5, 10))), "a new fight");
        assert!(!whole(&f.pack(view(2, 0.5, 10))));
        assert!(whole(&f.pack(view(2, 0.1, 10))), "a new chart resolution");
    }

    #[test]
    fn updates_are_numbered() {
        let mut f = Feed::default();
        let seqs: Vec<u64> = (0..3)
            .map(|_| f.pack(view(1, 0.5, 10)).seq.unwrap())
            .collect();
        assert_eq!(seqs, vec![1, 2, 3]);
        let json = serde_json::to_value(f.pack(view(1, 0.5, 10))).unwrap();
        assert_eq!(json["seq"], 4);
        assert_eq!(json["tailFrom"], 4);
        let mut g = Feed::default();
        let json = serde_json::to_value(g.pack(view(1, 0.5, 10))).unwrap();
        assert!(
            json.get("tailFrom").is_none(),
            "a whole view has no tailFrom"
        );
    }

    #[test]
    fn a_tail_keeps_the_last_tail_secs() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // 0.5 s a point: the last 6 of 10 points, from point 4 (2.0 s) on.
        let u = f.pack(view(1, 0.5, 10));
        assert_eq!(u.tail_from, Some(4));
        assert_eq!(u.view.timeline, vec![5, 6, 7, 8, 9, 10]);
        assert_eq!(u.view.hit_timeline.len(), 6);
        let a = &u.view.actors[0];
        assert_eq!(a.timeline, vec![5, 6, 7, 8, 9, 10]);
        assert_eq!(a.hit_timeline.len(), 6);
        assert_eq!(a.casts, vec![(2.0, 3), (4.5, 4)]);
    }

    #[test]
    fn a_tail_reaches_back_to_the_last_point_of_the_update_before() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // 20 points later: the last 6 would start at 24, but the update before ended at point 9.
        let u = f.pack(view(1, 0.5, 30));
        assert_eq!(u.tail_from, Some(9));
        assert_eq!(u.view.timeline.len(), 21);
    }

    #[test]
    fn a_tail_of_a_short_fight_is_all_of_it() {
        let mut f = Feed::default();
        f.pack(view(1, 1.0, 2));
        let u = f.pack(view(1, 1.0, 2));
        assert_eq!(u.tail_from, Some(0));
        assert_eq!(u.view.timeline, vec![1, 2]);
        assert_eq!(u.view.actors[0].casts.len(), 4);
    }

    #[test]
    fn actors_without_a_timeline_in_the_update_before_go_whole() {
        let mut f = Feed::default();
        let mut first = view(1, 0.5, 10);
        first.actors[0].timeline.clear();
        f.pack(first);
        let mut v = view(1, 0.5, 10);
        let mut new = v.actors[0].clone();
        new.id = 8;
        v.actors.push(new);
        let u = f.pack(v);
        assert_eq!(u.tail_from, Some(4));
        // Actor 7 had none before (left out of those with timelines); actor 8 is new.
        for a in &u.view.actors {
            assert_eq!(a.timeline.len(), 10, "actor {}", a.id);
            assert_eq!(a.casts.len(), 4, "actor {}", a.id);
        }
        // The update after that cuts both.
        let mut v = view(1, 0.5, 10);
        let mut new = v.actors[0].clone();
        new.id = 8;
        v.actors.push(new);
        assert!(f.pack(v).view.actors.iter().all(|a| a.timeline.len() == 6));
    }
    fn whole_ids(u: &Update) -> Vec<u64> {
        u.whole_actors.clone().unwrap_or_default()
    }

    #[test]
    fn an_actor_that_drops_out_and_comes_back_goes_whole_both_times() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // Left out of those with timelines: sent whole, empty.
        let mut out = view(1, 0.5, 10);
        out.actors[0].timeline.clear();
        out.actors[0].casts.clear();
        let u = f.pack(out);
        assert_eq!(u.tail_from, Some(4));
        assert_eq!(whole_ids(&u), vec![7]);
        assert!(u.view.actors[0].timeline.is_empty());
        // Back again: whole, as the receiver no longer has it.
        let u = f.pack(view(1, 0.5, 12));
        assert_eq!(whole_ids(&u), vec![7]);
        assert_eq!(u.view.actors[0].timeline.len(), 12);
        // Then cut again.
        let u = f.pack(view(1, 0.5, 12));
        assert!(whole_ids(&u).is_empty());
        assert_eq!(u.view.actors[0].timeline.len(), 6);
    }

    #[test]
    fn a_change_before_the_tail_sends_the_view_whole() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // Shorter than before.
        assert!(f.pack(view(1, 0.5, 8)).tail_from.is_none());
        assert!(f.pack(view(1, 0.5, 8)).tail_from.is_some());
        // An early point changed.
        let mut v = view(1, 0.5, 8);
        v.timeline[1] = 0;
        assert!(f.pack(v).tail_from.is_none());
        // Its hits.
        let mut v = view(1, 0.5, 8);
        v.timeline[1] = 0;
        f.pack(v.clone());
        v.hit_timeline[0] = (0, 0);
        assert!(f.pack(v).tail_from.is_none());
    }

    #[test]
    fn an_actor_changed_before_the_tail_goes_whole() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        let mut v = view(1, 0.5, 10);
        v.actors[0].timeline[0] = 99;
        let u = f.pack(v);
        assert_eq!(u.tail_from, Some(4));
        assert_eq!(whole_ids(&u), vec![7]);
        assert_eq!(u.view.actors[0].timeline.len(), 10);
    }

    #[test]
    fn an_actor_whose_skill_uses_before_the_tail_changed_goes_whole() {
        let mut f = Feed::default();
        f.pack(view(1, 0.5, 10));
        // A use recorded late, before the cut (at 2.0 s).
        let mut v = view(1, 0.5, 10);
        v.actors[0].casts.insert(1, (1.0, 9));
        let u = f.pack(v);
        assert_eq!(whole_ids(&u), vec![7]);
        assert_eq!(u.view.actors[0].casts.len(), 5);
        // Uses from the cut on only travel with the tail.
        let mut v = view(1, 0.5, 10);
        v.actors[0].casts.insert(1, (1.0, 9));
        v.actors[0].casts.push((4.8, 5));
        let u = f.pack(v);
        assert!(whole_ids(&u).is_empty());
        assert_eq!(u.view.actors[0].casts, vec![(2.0, 3), (4.5, 4), (4.8, 5)]);
    }

    #[test]
    fn an_actor_that_stopped_short_of_the_tail_is_cut() {
        let mut f = Feed::default();
        let mut v = view(1, 0.5, 10);
        v.actors[0].timeline.truncate(3);
        v.actors[0].hit_timeline.truncate(3);
        f.pack(v.clone());
        let u = f.pack(v);
        assert!(whole_ids(&u).is_empty());
        assert!(u.view.actors[0].timeline.is_empty());
        // Hits again later, after empty points: still a tail.
        let mut v = view(1, 0.5, 12);
        for i in 3..11 {
            v.actors[0].timeline[i] = 0;
            v.actors[0].hit_timeline[i] = (0, 0);
        }
        let u = f.pack(v);
        assert!(whole_ids(&u).is_empty());
        // From point 6 on.
        assert_eq!(u.view.actors[0].timeline, vec![0, 0, 0, 0, 0, 12]);
    }

    #[test]
    fn a_fetched_view_of_the_live_fight_is_numbered() {
        let u = Update {
            view: view(1, 0.5, 3),
            tail_from: None,
            whole_actors: None,
            seq: Some(5),
            stream: 1,
        };
        let json = serde_json::to_value(&u).unwrap();
        assert_eq!(json["seq"], 5);
        assert!(json.get("tailFrom").is_none() && json.get("wholeActors").is_none());
        let old = Update { seq: None, ..u };
        assert!(serde_json::to_value(&old).unwrap().get("seq").is_none());
    }
}
