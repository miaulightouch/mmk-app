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
use mmk_meter::feed::{Feed, Packed};
use mmk_meter::view::MeterView;
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use tokio::sync::{broadcast, watch};

const WEB_EVERY: Duration = Duration::from_millis(250);
/// Both are also in src/types.ts (types_ts.rs, a test), for the UI's receiving end.
#[cfg(test)]
pub(crate) use mmk_meter::feed::{FULL_EVERY, TAIL_SECS};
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
        }
    }
}

/// What sends `problem` and `problem-gone` (event name, payload).
type ProblemOut = dyn Fn(&str, serde_json::Value) + Send + Sync;

/// Problems told and not over yet, one of each kind (`where`), for a page that starts or comes back while they last
/// (the `problems` command, with the kept files `fs::Found` found); a page that listens all along hears `problem` and
/// `problem-gone` as they come. Managed from the start of setup, before anything can tell one, so none is told without
/// being kept; the pages are told once it [`listen`](Standing::listen)s (before that, none can listen).
#[derive(Default)]
pub struct Standing {
    kept: Mutex<Vec<Problem>>,
    /// Where `problem` and `problem-gone` go: the pages ([`emit`]), or what a test keeps.
    out: std::sync::OnceLock<Box<ProblemOut>>,
}

impl Standing {
    /// Tell the pages from now on.
    pub fn listen<R: Runtime>(&self, app: &AppHandle<R>) {
        let app = app.clone();
        self.send_to(move |name, v| emit(&app, name, v));
    }

    fn send_to(&self, out: impl Fn(&str, serde_json::Value) + Send + Sync + 'static) {
        let _ = self.out.set(Box::new(out));
    }

    fn send(&self, name: &str, v: impl Serialize) {
        if let (Some(out), Ok(v)) = (self.out.get(), serde_json::to_value(v)) {
            out(name, v);
        }
    }

    /// Tell the pages of `p`, and keep it for those that start or come back until its kind is [`over`](Self::over).
    pub fn tell(&self, p: Problem) {
        {
            let mut s = self.kept.lock();
            s.retain(|x| x.r#where != p.r#where);
            s.push(p.clone());
        }
        self.send("problem", p);
    }

    /// The problem of kind `kind` (its `where`) is over: the pages drop it. Nothing is told when none was standing.
    pub fn over(&self, kind: &str) {
        let was = {
            let mut s = self.kept.lock();
            let n = s.len();
            s.retain(|x| x.r#where != kind);
            s.len() < n
        };
        if was {
            self.send("problem-gone", kind);
        }
    }

    /// One source's problem, told as its message's key (`Problem::kind`): `now` in place of `was` (None: none). The one
    /// before is over when it is not the same; the one now is told (again: a page may have missed it).
    pub fn change(&self, was: Option<&crate::msg::Msg>, now: Option<&crate::msg::Msg>) {
        if let Some(was) = was.filter(|w| Some(*w) != now) {
            self.over(&Problem::kind(was));
        }
        if let Some(m) = now {
            self.tell(Problem {
                r#where: Problem::kind(m),
                message: m.clone(),
            });
        }
    }

    /// Those standing now, after the kept files found not to read or open (`found`): what a page that starts or comes
    /// back shows.
    pub fn with_found(&self, found: &crate::fs::Found) -> Vec<Problem> {
        let mut all = found.told();
        all.extend(self.kept.lock().iter().cloned());
        all
    }
}

/// A failure the user is to see (the status bar): `where` names its kind (the page keeps one of each, and drops it on
/// `problem-gone`), `message` is what is shown (the page puts it in its language). No paths: web clients get it too.
/// Told with [`Standing`] (or by [`crate::fs::Found`], for kept files), so that a page that starts or comes back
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
pub fn emit<R: Runtime, S: Serialize + Clone>(app: &AppHandle<R>, name: &str, payload: S) {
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
    let u = Update::of(hub.window.lock().pack(v));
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
        hub.window.lock().start_over();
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
        let u = Update::of(hub.web.lock().pack(v));
        if let Ok(json) = serde_json::to_string(&u) {
            let _ = hub.tx.send(Arc::new(("meter".to_string(), json)));
        }
    }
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
            Stream::Window => hub.window.lock().seq(),
            Stream::Web => hub.web.lock().seq(),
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

impl Update {
    /// An update of this run's stream.
    fn of(p: Packed) -> Update {
        Update {
            view: p.view,
            tail_from: p.tail_from,
            whole_actors: p.whole_actors,
            seq: Some(p.seq),
            stream: stream_id(),
        }
    }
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

/// The IPv4 interfaces, by name, and their addresses.
type Interfaces = Vec<(String, std::net::IpAddr)>;

/// The IPv4 interfaces other devices can reach this PC on, by name, Wi-Fi / Ethernet before virtual
/// adapters.
fn interfaces() -> Interfaces {
    let mut found: Interfaces = if_addrs::get_if_addrs()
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

/// What the server is, taken from the hub one lock at a time, each let go before the next is taken: the interfaces
/// are listed (a system call) and the QR codes drawn with nothing locked (E21). `None` while the server is off.
struct Serving {
    port: u16,
    error: Option<Msg>,
    key: String,
    admin_key: String,
    /// This PC's name on the tailnet, while the server has Tailscale's certificate.
    domain: Option<String>,
    /// Why there is no https link, to show.
    https_off: Option<Msg>,
}

fn serving(hub: &Hub) -> Option<Serving> {
    let (port, error) = {
        let running = hub.running.lock();
        let r = running.as_ref()?;
        (r.port, r.error.lock().clone())
    };
    let (domain, https_off) = match hub.https.lock().as_ref() {
        Some(crate::tailscale::Https::Ready { domain, .. }) => (Some(domain.clone()), None),
        Some(crate::tailscale::Https::Off(why)) => (None, Some(why.clone())),
        None => (None, None),
    };
    let key = hub.key.lock().clone();
    let admin_key = hub.admin_key.lock().clone();
    Some(Serving {
        port,
        error,
        key,
        admin_key,
        domain,
        https_off,
    })
}

/// Addresses the server can be opened at, one per IPv4 interface.
pub fn access<R: Runtime>(app: &AppHandle<R>) -> Access {
    access_of(serving(&app.state::<Hub>()), interfaces)
}

fn qr(url: &str) -> String {
    qrcode::QrCode::new(url.as_bytes())
        .map(|c| {
            c.render::<qrcode::render::svg::Color>()
                .min_dimensions(220, 220)
                .quiet_zone(true)
                .build()
        })
        .unwrap_or_default()
}

/// [`access`] of what the server is and the interfaces there are (listed only while it is on).
fn access_of(s: Option<Serving>, ifaces: impl FnOnce() -> Interfaces) -> Access {
    let Some(s) = s else {
        return Access {
            running: false,
            error: None,
            urls: vec![],
            https_off: None,
        };
    };
    let urls = ifaces()
        .into_iter()
        .map(|(name, ip)| {
            // On the tailnet, at this PC's name there over https; elsewhere over http.
            let with = |key: &str| match &s.domain {
                Some(d) if crate::tailscale::is_tailnet_ip(&ip) => {
                    format!("https://{d}:{}/?k={key}", s.port)
                }
                _ => format!("http://{ip}:{}/?k={key}", s.port),
            };
            let url = with(&s.key);
            let admin_url = (!s.admin_key.is_empty()).then(|| with(&s.admin_key));
            AccessUrl {
                name,
                qr: qr(&url),
                admin_qr: admin_url.as_deref().map(qr),
                admin_url,
                url,
            }
        })
        .collect();
    Access {
        running: s.error.is_none(),
        error: s.error,
        urls,
        https_off: s.https_off,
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
pub fn links<R: Runtime>(app: &AppHandle<R>) -> Option<Links> {
    links_from(serving(&app.state::<Hub>()), interfaces)
}

/// [`links`] of what the server is and the interfaces there are (listed only while it serves).
fn links_from(s: Option<Serving>, ifaces: impl FnOnce() -> Interfaces) -> Option<Links> {
    let s = s.filter(|s| s.error.is_none())?;
    Some(links_of(
        s.port,
        &s.key,
        ifaces().first().map(|(_, ip)| *ip),
    ))
}

/// [`links`] of the server's port and key, and the first interface's address.
fn links_of(port: u16, key: &str, lan: Option<std::net::IpAddr>) -> Links {
    let base = |host: &str| format!("http://{host}:{port}/");
    let lan_base = lan.map(|ip| base(&ip.to_string()));
    let local_base = base("localhost");
    Links {
        local: format!("{local_base}?k={key}"),
        lan: lan_base.as_ref().map(|b| format!("{b}?k={key}")),
        shown: lan_base.unwrap_or(local_base),
    }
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

    #[test]
    fn the_links_lead_with_the_network_and_fall_back_to_this_pc() {
        let l = links_of(16800, "k1", Some("192.168.1.5".parse().unwrap()));
        assert_eq!(l.local, "http://localhost:16800/?k=k1");
        assert_eq!(l.lan.as_deref(), Some("http://192.168.1.5:16800/?k=k1"));
        assert_eq!(l.shown, "http://192.168.1.5:16800/");
        let l = links_of(16800, "k1", None);
        assert_eq!(l.lan, None);
        assert_eq!(l.shown, "http://localhost:16800/");
    }

    #[test]
    fn the_addresses_are_https_on_the_tailnet_and_carry_the_admin_key_when_there_is_one() {
        let s = |admin_key: &str, domain: Option<&str>| Serving {
            port: 16800,
            error: None,
            key: "view".into(),
            admin_key: admin_key.into(),
            domain: domain.map(String::from),
            https_off: None,
        };
        let ifaces = || {
            vec![
                ("lan".to_string(), "192.168.1.5".parse().unwrap()),
                ("ts".to_string(), "100.64.0.1".parse().unwrap()),
            ]
        };
        let a = access_of(Some(s("admin", Some("host.example"))), ifaces);
        assert!(a.running);
        let urls: Vec<_> = a
            .urls
            .iter()
            .map(|u| (u.url.as_str(), u.admin_url.as_deref()))
            .collect();
        assert_eq!(
            urls,
            [
                (
                    "http://192.168.1.5:16800/?k=view",
                    Some("http://192.168.1.5:16800/?k=admin")
                ),
                (
                    "https://host.example:16800/?k=view",
                    Some("https://host.example:16800/?k=admin")
                ),
            ]
        );
        assert!(a.urls.iter().all(|u| !u.qr.is_empty()));
        // The admin address has its own code, of that address.
        for u in &a.urls {
            let admin = u.admin_url.as_deref().unwrap();
            assert_eq!(u.admin_qr.as_deref(), Some(qr(admin).as_str()));
            assert_ne!(u.admin_qr.as_deref(), Some(u.qr.as_str()));
        }
        let a = access_of(Some(s("", None)), ifaces);
        assert!(
            a.urls
                .iter()
                .all(|u| u.admin_url.is_none() && u.admin_qr.is_none())
        );
        assert!(a.urls[1].url.starts_with("http://100.64.0.1:16800/"));
        let off = access_of(None, || -> Interfaces { panic!("listed while off") });
        assert!(!off.running && off.urls.is_empty());
        // Not serving (the port was taken): said, with why, and why there is no https link.
        let failed = access_of(
            Some(Serving {
                error: Some(Msg::key("err.web.portUnavailable")),
                https_off: Some(Msg::key("err.tailscale.disabled")),
                ..s("", None)
            }),
            ifaces,
        );
        assert!(!failed.running);
        assert_eq!(failed.error, Some(Msg::key("err.web.portUnavailable")));
        assert_eq!(failed.https_off, Some(Msg::key("err.tailscale.disabled")));
    }

    /// A hub serving on 16800 with the view key "view" and the admin key "admin", `error` its state, `https` what
    /// Tailscale's certificate is.
    fn hub_serving(error: Option<Msg>, https: Option<crate::tailscale::Https>) -> Hub {
        let hub = Hub::new();
        *hub.key.lock() = "view".into();
        *hub.admin_key.lock() = "admin".into();
        *hub.running.lock() = Some(Running {
            port: 16800,
            task: tauri::async_runtime::spawn(async {}),
            ticker: tauri::async_runtime::spawn(async {}),
            tailscale: false,
            https: tauri::async_runtime::spawn(async {}),
            error: Arc::new(Mutex::new(error)),
        });
        *hub.https.lock() = https;
        hub
    }

    /// TLS settings with no certificate: what `Https::Ready` holds does not matter here, only its domain.
    fn no_certificate() -> Arc<tokio_rustls::rustls::ServerConfig> {
        use tokio_rustls::rustls;
        #[derive(Debug)]
        struct None_;
        impl rustls::server::ResolvesServerCert for None_ {
            fn resolve(
                &self,
                _: rustls::server::ClientHello<'_>,
            ) -> Option<Arc<rustls::sign::CertifiedKey>> {
                None
            }
        }
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        Arc::new(
            rustls::ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_cert_resolver(Arc::new(None_)),
        )
    }

    /// Each part of what the server is comes from its own place in the hub: the view key is not the admin key,
    /// the state's error and why there is no https link are kept, and the tailnet name is taken while there is
    /// a certificate.
    #[test]
    fn what_the_server_is_is_taken_from_the_hub_part_by_part() {
        assert!(serving(&Hub::new()).is_none());
        let failed = Msg::key("err.web.portUnavailable");
        let no_https = Msg::key("err.tailscale.disabled");
        let s = serving(&hub_serving(
            Some(failed.clone()),
            Some(crate::tailscale::Https::Off(no_https.clone())),
        ))
        .unwrap();
        assert_eq!(s.port, 16800);
        assert_eq!((s.key.as_str(), s.admin_key.as_str()), ("view", "admin"));
        assert_eq!(s.error, Some(failed));
        assert_eq!(s.https_off, Some(no_https));
        assert_eq!(s.domain, None);
        let s = serving(&hub_serving(
            None,
            Some(crate::tailscale::Https::Ready {
                domain: "host.example".into(),
                config: no_certificate(),
            }),
        ))
        .unwrap();
        assert_eq!(s.error, None);
        assert_eq!(s.domain.as_deref(), Some("host.example"));
        assert_eq!(s.https_off, None);
        let s = serving(&hub_serving(None, None)).unwrap();
        assert_eq!((s.domain, s.https_off), (None, None));
    }

    /// The page's links: none while the server is off or could not start (and no interfaces listed then); on
    /// the network at the first interface listed.
    #[test]
    fn the_links_are_at_the_first_interface_and_none_while_not_serving() {
        let unlisted = || -> Interfaces { panic!("listed while not serving") };
        let s = |error: Option<Msg>| Serving {
            port: 16800,
            error,
            key: "view".into(),
            admin_key: "admin".into(),
            domain: None,
            https_off: None,
        };
        assert!(links_from(None, unlisted).is_none());
        assert!(links_from(Some(s(Some(Msg::key("err.web.portUnavailable")))), unlisted).is_none());
        let l = links_from(Some(s(None)), || {
            vec![
                ("lan".to_string(), "192.168.1.5".parse().unwrap()),
                ("ts".to_string(), "100.64.0.1".parse().unwrap()),
            ]
        })
        .unwrap();
        assert_eq!(l.lan.as_deref(), Some("http://192.168.1.5:16800/?k=view"));
        assert_eq!(l.local, "http://localhost:16800/?k=view");
    }

    /// Through the app: the addresses are this PC's interfaces, and the link on the network the first of them.
    /// (On a PC with no interface other devices can reach, both are empty and this shows only that.)
    #[test]
    fn the_app_lists_this_pcs_interfaces() {
        let app = tauri::test::mock_app();
        app.manage(hub_serving(None, None));
        let here = interfaces();
        let a = access(app.handle());
        let names: Vec<&str> = a.urls.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(
            names,
            here.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
        );
        let l = links(app.handle()).unwrap();
        assert_eq!(
            l.lan,
            here.first()
                .map(|(_, ip)| format!("http://{ip}:16800/?k=view"))
        );
    }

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

    /// What a test `Standing` sent, in order, as `(event, where)`.
    type Sent = Arc<Mutex<Vec<(String, String)>>>;

    /// A `Standing` whose `problem` and `problem-gone` are kept ([`Sent`]).
    fn standing() -> (Standing, Sent) {
        let s = Standing::default();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let to = sent.clone();
        s.send_to(move |name, v| {
            let kind = match &v {
                serde_json::Value::String(k) => k.clone(),
                v => v["where"].as_str().unwrap_or_default().to_string(),
            };
            to.lock().push((name.to_string(), kind));
        });
        (s, sent)
    }

    fn told(w: &str, m: &str) -> Problem {
        Problem {
            r#where: w.into(),
            message: Msg::text(m),
        }
    }

    fn kinds(list: Vec<Problem>) -> Vec<(String, String)> {
        list.into_iter()
            .map(|p| (p.r#where, Problem::kind(&p.message)))
            .collect()
    }

    fn sent(of: &Mutex<Vec<(String, String)>>) -> Vec<(String, String)> {
        std::mem::take(&mut *of.lock())
    }

    fn ev(name: &str, kind: &str) -> (String, String) {
        (name.into(), kind.into())
    }

    #[test]
    fn a_problem_told_is_sent_and_kept_once_of_each_kind_until_over() {
        let (s, out) = standing();
        let none = crate::fs::Found::default();
        s.tell(told("startLive", "no driver"));
        s.tell(told("diskFull", "full"));
        // Told again: sent again, and kept once (the newest).
        s.tell(told("startLive", "no adapter"));
        assert_eq!(
            sent(&out),
            [
                ev("problem", "startLive"),
                ev("problem", "diskFull"),
                ev("problem", "startLive")
            ]
        );
        assert_eq!(
            kinds(s.with_found(&none)),
            [
                ("diskFull".into(), "full".into()),
                ("startLive".into(), "no adapter".into())
            ]
        );
        s.over("startLive");
        assert_eq!(sent(&out), [ev("problem-gone", "startLive")]);
        // Not standing (any more): nothing is sent.
        s.over("startLive");
        s.over("neverTold");
        assert_eq!(sent(&out), []);
        assert_eq!(kinds(s.with_found(&none)).len(), 1);
    }

    /// Once it listens, what is told and over reaches the pages: here a web client's, through the app's hub.
    #[test]
    fn a_problem_told_once_it_listens_reaches_the_pages() {
        let app = tauri::test::mock_app();
        app.manage(Hub::new());
        let mut rx = app.state::<Hub>().tx.subscribe();
        let s = Standing::default();
        s.listen(app.handle());
        s.tell(told("startLive", "no driver"));
        s.over("startLive");
        let got: Vec<(String, String)> = std::iter::from_fn(|| rx.try_recv().ok())
            .map(|m| (m.0.clone(), m.1.clone()))
            .collect();
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].0, "problem");
        assert!(got[0].1.contains("startLive"), "{got:?}");
        assert_eq!(got[1], ("problem-gone".into(), "\"startLive\"".into()));
    }

    /// Told before anything listens (no page yet): kept all the same, for the pages that ask once they start.
    #[test]
    fn a_problem_told_before_the_pages_listen_is_kept() {
        let s = Standing::default();
        s.tell(told("startLive", "no driver"));
        assert_eq!(
            kinds(s.with_found(&crate::fs::Found::default())),
            [("startLive".into(), "no driver".into())]
        );
    }

    /// One source's problem (progress.json's): told as its key, the one before over when another comes or none.
    #[test]
    fn a_change_of_one_sources_problem_ends_the_one_before() {
        let (s, out) = standing();
        let (unreadable, unwritable) = (
            Msg::key("err.progress.unreadable"),
            Msg::key("err.progress.unwritable"),
        );
        let (first, second) = (Problem::kind(&unreadable), Problem::kind(&unwritable));
        s.change(None, Some(&unreadable));
        assert_eq!(sent(&out), [ev("problem", &first)]);
        // The same again: told again, not ended.
        s.change(Some(&unreadable), Some(&unreadable));
        assert_eq!(sent(&out), [ev("problem", &first)]);
        s.change(Some(&unreadable), Some(&unwritable));
        assert_eq!(
            sent(&out),
            [ev("problem-gone", &first), ev("problem", &second)]
        );
        s.change(Some(&unwritable), None);
        assert_eq!(sent(&out), [ev("problem-gone", &second)]);
        s.change(None, None);
        assert_eq!(sent(&out), []);
        assert!(s.with_found(&crate::fs::Found::default()).is_empty());
    }

    /// What a page that starts or comes back is given: the kept files found not to read, and those told and not over.
    #[test]
    fn the_problems_standing_are_the_kept_files_found_and_those_told() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, b"{damaged").unwrap();
        let found = crate::fs::Found::default();
        let _ = crate::fs::load_json::<serde_json::Value>("config", &path, &found);
        let s = Standing::default();
        s.tell(told("startLive", "no driver"));
        let wheres: Vec<_> = s
            .with_found(&found)
            .into_iter()
            .map(|p| p.r#where)
            .collect();
        assert_eq!(wheres, ["kept:config.json", "startLive"]);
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
