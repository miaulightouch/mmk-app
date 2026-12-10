//! Floating windows over the game. Each is a window of its own (transparent, no frame, above other windows, not in the
//! taskbar) showing a page of the UI (`#/overlay/<name>`, src/overlay/).
//!
//! A window is either being placed (`OverlayFrame::pinned` false: a handle to drag it by, a button to pin it, it takes the
//! mouse) or pinned (no handle, the mouse goes through it to the game). A pinned notice window is open only while it
//! has something to show; the others are open while the settings ask for them. A pinned window tied to the game's window
//! (`OverlayFrame::rel_x`) follows it, and is hidden while the game is not to be seen. The ranking keeps showing the last
//! fight until the next one starts.
//!
//! Three windows so far: the notices' (`Channel::Overlay`: the `Sink` here hands each notice to it), the minimap's
//! (drawn over the game's own, from where we and our party are: map.rs) and the damage ranking's.
use crate::notify::{Channel, Device, Notice, Sink, Undelivered};
use crate::{App, save_config};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

/// Where a window is first: this far (logical pixels) from the corner of the screen.
const MARGIN: f64 = 24.0;

/// The floating windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Widget {
    Notice,
    Minimap,
    Meter,
    Altering,
}

/// What sets a window apart from the others: everything about a widget that is not in its page.
struct Spec {
    label: &'static str,
    page: &'static str,
    /// Its size before the page says what it needs (logical pixels, at the scale of 100).
    size: (f64, f64),
    /// Where it is first, as a corner of the main screen: (at the right, at the bottom, further from the top by
    /// the margin again).
    corner: (bool, bool),
    /// It shows what the game shows (the minimap, the lists), so it goes while the game is not in front. A notice is
    /// for the user wherever they are: its window stays where it was.
    needs_game: bool,
}

impl Widget {
    /// Every widget, in the order of `index` (a test holds them to it: a new one is listed here, in `spec`, and in
    /// the config's `frame`/`frame_mut`/`on`, which the compiler checks).
    const ALL: [Widget; 4] = [
        Widget::Notice,
        Widget::Minimap,
        Widget::Meter,
        Widget::Altering,
    ];

    fn index(self) -> usize {
        self as usize
    }

    const fn spec(self) -> Spec {
        match self {
            Widget::Notice => Spec {
                label: "ov-notice",
                page: "index.html#/overlay/notice",
                size: (340.0, 120.0),
                corner: (true, true),
                needs_game: false,
            },
            Widget::Minimap => Spec {
                label: "ov-minimap",
                page: "index.html#/overlay/minimap",
                size: (200.0, 232.0),
                corner: (true, false),
                needs_game: true,
            },
            Widget::Meter => Spec {
                label: "ov-meter",
                page: "index.html#/overlay/meter",
                size: (260.0, 200.0),
                corner: (false, false),
                needs_game: true,
            },
            Widget::Altering => Spec {
                label: "ov-altering",
                page: "index.html#/overlay/altering",
                size: (280.0, 160.0),
                corner: (false, true),
                needs_game: true,
            },
        }
    }

    fn label(self) -> &'static str {
        self.spec().label
    }
}

/// Where a floating window is and how it is held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OverlayFrame {
    /// The handle is hidden and the mouse goes through the window.
    pub pinned: bool,
    /// Its top left corner on the desktop (pixels); none: not placed yet.
    pub x: Option<i32>,
    pub y: Option<i32>,
    /// Size, percent.
    pub scale: u32,
    /// Pinned: where the window is in the game's window (fractions of its width and height), and the game window's
    /// height then; the window follows the game and grows or shrinks with it. None: not tied to the game.
    pub rel_x: Option<f64>,
    pub rel_y: Option<f64>,
    pub ref_h: Option<u32>,
}

impl Default for OverlayFrame {
    fn default() -> Self {
        Self {
            pinned: false,
            x: None,
            y: None,
            scale: 100,
            rel_x: None,
            rel_y: None,
            ref_h: None,
        }
    }
}

impl OverlayFrame {
    pub fn clamped(mut self) -> Self {
        self.scale = self.scale.clamp(50, 300);
        self
    }
}

/// The floating windows' settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OverlayConfig {
    pub notice: OverlayFrame,
    /// Seconds a notice stays (0: until closed).
    pub notice_secs: u32,
    pub minimap: MinimapConfig,
    pub meter: MeterConfig,
    pub altering: AlteringConfig,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            notice: OverlayFrame::default(),
            notice_secs: 8,
            minimap: MinimapConfig::default(),
            meter: MeterConfig::default(),
            altering: AlteringConfig::default(),
        }
    }
}

impl OverlayConfig {
    pub fn clamped(mut self) -> Self {
        self.notice = self.notice.clamped();
        self.notice_secs = self.notice_secs.min(300);
        self.minimap.frame = self.minimap.frame.clamped();
        self.minimap.radius = self.minimap.radius.clamp(10, 100);
        self.meter.frame = self.meter.frame.clamped();
        self.meter.rows = self.meter.rows.clamp(1, 10);
        self.meter.opacity = self.meter.opacity.clamp(30, 100);
        self.altering.frame = self.altering.frame.clamped();
        self
    }

    /// What the windows themselves set (where they are, whether they are pinned and tied to the game) is `now`'s,
    /// whatever a settings form that was loaded earlier holds; the rest (the scale…) is this one's. Every window
    /// there is, by `Widget::ALL`.
    pub fn keep_placement_of(&mut self, now: &OverlayConfig) {
        for w in Widget::ALL {
            let (f, n) = (self.frame_mut(w), now.frame(w));
            (f.x, f.y, f.pinned) = (n.x, n.y, n.pinned);
            (f.rel_x, f.rel_y, f.ref_h) = (n.rel_x, n.rel_y, n.ref_h);
        }
    }

    /// The window is asked for by the settings (the notices' is made as a notice comes, so it always is).
    fn on(&self, w: Widget) -> bool {
        match w {
            Widget::Notice => true,
            Widget::Minimap => self.minimap.on,
            Widget::Meter => self.meter.on,
            Widget::Altering => self.altering.on,
        }
    }

    fn frame(&self, w: Widget) -> &OverlayFrame {
        match w {
            Widget::Notice => &self.notice,
            Widget::Minimap => &self.minimap.frame,
            Widget::Meter => &self.meter.frame,
            Widget::Altering => &self.altering.frame,
        }
    }

    fn frame_mut(&mut self, w: Widget) -> &mut OverlayFrame {
        match w {
            Widget::Notice => &mut self.notice,
            Widget::Minimap => &mut self.minimap.frame,
            Widget::Meter => &mut self.meter.frame,
            Widget::Altering => &mut self.altering.frame,
        }
    }
}

/// What the altering (加工) facilities are making.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct AlteringConfig {
    pub on: bool,
    pub frame: OverlayFrame,
}

/// The damage ranking of the fight going on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MeterConfig {
    pub on: bool,
    pub frame: OverlayFrame,
    /// How many rows (the best ones).
    pub rows: u32,
    /// How opaque the window is, percent.
    pub opacity: u32,
}

impl Default for MeterConfig {
    fn default() -> Self {
        Self {
            on: false,
            frame: OverlayFrame::default(),
            rows: 6,
            opacity: 90,
        }
    }
}

/// The minimap drawn over the game's own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MinimapConfig {
    pub on: bool,
    pub frame: OverlayFrame,
    /// How far the map reaches from us, metres (the game's own minimap reaches about 28).
    pub radius: u32,
    /// Mark our party.
    pub party: bool,
    /// Mark chests in view.
    pub chests: bool,
    /// Mark the orbs of quests in view.
    pub orbs: bool,
}

impl Default for MinimapConfig {
    fn default() -> Self {
        Self {
            on: false,
            frame: OverlayFrame::default(),
            radius: 28,
            party: true,
            chests: false,
            orbs: false,
        }
    }
}

/// What one window holds in the running app.
#[derive(Default)]
struct Slot {
    /// Its page is listening (it asked for what came before: `overlay_take`).
    ready: AtomicBool,
    /// What came while it was not: notices (each), or the latest of the minimap (one).
    pending: Mutex<Vec<String>>,
    /// The latest move of the window; only its own save goes through.
    moved: AtomicU64,
    /// Opening, in another thread now.
    opening: AtomicBool,
    /// Hidden because the game's window is not to be seen.
    hidden: AtomicBool,
    /// The zoom it has now (f64 bits; 0: none yet), with the game's size in it.
    zoom: AtomicU64,
    /// What its page asked for (css pixels), to size it again when the zoom changes.
    fit: Mutex<(f64, f64)>,
}

/// Lets one item through now and then, and keeps the latest of those it holds back, so that the last of a run is not
/// lost: the caller sends what `flush` returns once the wait is over.
#[derive(Debug)]
struct Gate<T> {
    last: Option<Instant>,
    held: Option<T>,
    /// A flush is on its way.
    waiting: bool,
}

impl<T> Default for Gate<T> {
    fn default() -> Self {
        Self {
            last: None,
            held: None,
            waiting: false,
        }
    }
}

/// What `Gate::offer` says to do with an item.
#[derive(Debug, PartialEq)]
enum Offer<T> {
    /// Send it now.
    Send(T),
    /// Held; `Some(wait)`: flush after that long (none: a flush is already coming).
    Held(Option<Duration>),
}

impl<T> Gate<T> {
    fn offer(&mut self, now: Instant, every: Duration, item: T) -> Offer<T> {
        let since = self.last.map(|t| now.saturating_duration_since(t));
        match since {
            Some(d) if d < every => {
                self.held = Some(item);
                if self.waiting {
                    Offer::Held(None)
                } else {
                    self.waiting = true;
                    Offer::Held(Some(every - d))
                }
            }
            _ => {
                self.last = Some(now);
                self.held = None;
                Offer::Send(item)
            }
        }
    }

    /// The wait is over: what was held back, if anything.
    fn flush(&mut self, now: Instant) -> Option<T> {
        self.waiting = false;
        let item = self.held.take();
        if item.is_some() {
            self.last = Some(now);
        }
        item
    }
}

/// The ranking window is asked for: the engine makes meter views for it even with the main window in the tray.
pub fn meter_wanted(app: &AppHandle) -> bool {
    app.try_state::<Overlay>()
        .is_some_and(|o| o.meter_on.load(Ordering::Relaxed))
}

/// The ranking goes out at most this often.
const RANK_EVERY: Duration = Duration::from_millis(200);

/// What the windows hold in the running app.
#[derive(Default)]
pub struct Overlay {
    slots: [Slot; Widget::ALL.len()],
    /// The settings ask for the ranking window (read by the engine for every packet, so not behind the config lock).
    meter_on: AtomicBool,
    /// The follower of the game window is running.
    following: AtomicBool,
    /// The ranking waiting to go out (see `Gate`).
    rank: Mutex<Gate<Ranking>>,
}

impl Overlay {
    fn of(&self, w: Widget) -> &Slot {
        &self.slots[w.index()]
    }
}

fn frame(app: &AppHandle, w: Widget) -> OverlayFrame {
    app.state::<App>().config.lock().overlay.frame(w).clone()
}

/// The zoom a window should have: its own scale, and the game window's size against what it was when pinned.
fn zoom_for(f: &OverlayFrame, game: Option<crate::gamewin::Rect>) -> f64 {
    let own = f64::from(f.scale) / 100.0;
    match (f.pinned, f.ref_h, game) {
        (true, Some(r), Some(g)) if r > 0 => (own * f64::from(g.h) / f64::from(r)).clamp(0.3, 4.0),
        _ => own,
    }
}

/// Where a pinned window should be on the desktop, when it is tied to the game.
fn target_for(
    f: &OverlayFrame,
    game: Option<crate::gamewin::Rect>,
) -> Option<PhysicalPosition<i32>> {
    match (f.pinned, f.rel_x, f.rel_y, game) {
        (true, Some(rx), Some(ry), Some(g)) => Some(PhysicalPosition::new(
            g.x + (rx * f64::from(g.w)).round() as i32,
            g.y + (ry * f64::from(g.h)).round() as i32,
        )),
        _ => None,
    }
}

/// Where a window at `p` is in the game's window, as `OverlayFrame` holds it: fractions of its width and height, and
/// its height.
fn rel_of(p: PhysicalPosition<i32>, g: crate::gamewin::Rect) -> (f64, f64, u32) {
    (
        f64::from(p.x - g.x) / f64::from(g.w.max(1)),
        f64::from(p.y - g.y) / f64::from(g.h.max(1)),
        g.h.max(1) as u32,
    )
}

/// Set the zoom and the size that goes with it.
fn zoom(app: &AppHandle, w: Widget, win: &tauri::WebviewWindow, z: f64) {
    let slot = app.state::<Overlay>();
    let slot = slot.of(w);
    if slot.zoom.swap(z.to_bits(), Ordering::SeqCst) == z.to_bits() {
        return;
    }
    let _ = win.set_zoom(z);
    let (cw, ch) = *slot.fit.lock();
    if cw > 0.0 {
        let _ = win.set_size(tauri::LogicalSize::new(cw * z, ch * z));
    }
}

/// Whether a window tied to the game is shown, as the game's window is: one that shows the game's view only while the
/// game is in front (not covered by another program's window, nor minimized, nor closed).
fn visible(needs_game: bool, look: &crate::gamewin::Look) -> bool {
    !needs_game || look.shows_game()
}

/// How the follower's rounds are timed: the cost of watching the game window, logged once a minute while it runs.
#[derive(Default)]
struct Rounds {
    n: u32,
    total: Duration,
    max: Duration,
    since: Option<Instant>,
}

impl Rounds {
    /// One round took `d`; the line to log once a minute has gone by.
    fn add(&mut self, now: Instant, d: Duration) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        self.n += 1;
        self.total += d;
        self.max = self.max.max(d);
        if now.saturating_duration_since(since) < Duration::from_secs(60) {
            return None;
        }
        let line = format!(
            "overlay: {} rounds watching the game window, {:.2} ms each, {:.2} ms at most",
            self.n,
            self.total.as_secs_f64() * 1000.0 / f64::from(self.n),
            self.max.as_secs_f64() * 1000.0
        );
        *self = Self::default();
        Some(line)
    }
}

/// Keep the pinned windows on the game window: where they were put in it, and as big as it has grown; the ones that show
/// the game's view go while it is not to be seen.
fn follow(app: AppHandle) {
    std::thread::spawn(move || {
        let mut rounds = Rounds::default();
        loop {
            std::thread::sleep(Duration::from_millis(400));
            let began = Instant::now();
            let mut look = None;
            for w in Widget::ALL {
                let Some(win) = app.get_webview_window(w.label()) else {
                    continue;
                };
                let f = frame(&app, w);
                if !f.pinned || f.rel_x.is_none() {
                    continue;
                }
                let look = look.get_or_insert_with(crate::gamewin::look);
                let st = app.state::<Overlay>();
                let hidden = &st.of(w).hidden;
                if visible(w.spec().needs_game, look) {
                    if hidden.swap(false, Ordering::SeqCst) {
                        let _ = win.show();
                    }
                } else if !hidden.swap(true, Ordering::SeqCst) {
                    let _ = win.hide();
                }
                // Nowhere to put it while the game's window is not there.
                let Some(game) = look.rect else { continue };
                zoom(&app, w, &win, zoom_for(&f, Some(game)));
                if let Some(t) = target_for(&f, Some(game))
                    && win.outer_position().is_ok_and(|p| p != t)
                {
                    let _ = win.set_position(t);
                }
            }
            if look.is_some()
                && let Some(line) = rounds.add(Instant::now(), began.elapsed())
            {
                crate::log::info(format_args!("{line}"));
            }
        }
    });
}

fn save(app: &AppHandle) {
    let st = app.state::<App>();
    if let Err(e) = save_config(&st) {
        crate::log::warn(format_args!("overlay: could not save the settings: {e}"));
    }
}

/// Where a window goes when it has no place yet: the bottom right of the main screen (the minimap, a little higher up
/// the right edge).
fn start_position(app: &AppHandle, w: Widget, scale: f64) -> Option<PhysicalPosition<i32>> {
    let spec = w.spec();
    let size = spec.size;
    let m = app.primary_monitor().ok()??;
    let f = m.scale_factor();
    let (pw, ph) = ((size.0 * scale * f) as i32, (size.1 * scale * f) as i32);
    let (mw, mh) = (m.size().width as i32, m.size().height as i32);
    let margin = (MARGIN * f) as i32;
    let (right, bottom) = spec.corner;
    let x = if right {
        m.position().x + mw - pw - margin
    } else {
        m.position().x + margin
    };
    let y = if bottom {
        m.position().y + mh - ph - margin * 2
    } else {
        m.position().y + margin * 2
    };
    Some(PhysicalPosition::new(x, y))
}

/// Make the window, in another thread (a window made inside a command of the window's own can hang).
fn open(app: &AppHandle, w: Widget) {
    let st = app.state::<Overlay>();
    if st.of(w).opening.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = build(&app, w) {
            crate::log::warn(format_args!("overlay: window: {e}"));
        }
        app.state::<Overlay>()
            .of(w)
            .opening
            .store(false, Ordering::SeqCst);
    });
}

fn build(app: &AppHandle, w: Widget) -> tauri::Result<()> {
    if app.get_webview_window(w.label()).is_some() {
        return Ok(());
    }
    app.state::<Overlay>()
        .of(w)
        .ready
        .store(false, Ordering::SeqCst);
    let f = frame(app, w);
    let game = if f.pinned && f.rel_x.is_some() {
        crate::gamewin::client()
    } else {
        None
    };
    let scale = zoom_for(&f, game);
    let size = w.spec().size;
    let gpu = app.state::<App>().gpu;
    // The same arguments as the main window's: windows of one app must be made alike.
    let base = app
        .config()
        .app
        .windows
        .iter()
        .find(|x| x.label == crate::web::MAIN_WINDOW)
        .and_then(|x| x.additional_browser_args.clone())
        .unwrap_or_default();
    let win = WebviewWindowBuilder::new(app, w.label(), WebviewUrl::App(w.spec().page.into()))
        .title("MMK")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .inner_size(size.0 * scale, size.1 * scale)
        .additional_browser_args(&crate::browser_args(&base, gpu))
        .build()?;
    let _ = win.set_zoom(scale);
    app.state::<Overlay>()
        .of(w)
        .zoom
        .store(scale.to_bits(), Ordering::SeqCst);
    let at = match (f.x, f.y) {
        _ if target_for(&f, game).is_some() => target_for(&f, game),
        (Some(x), Some(y)) => Some(PhysicalPosition::new(x, y)),
        _ => start_position(app, w, scale),
    };
    if let Some(p) = at {
        let _ = win.set_position(p);
    }
    let _ = win.set_ignore_cursor_events(f.pinned);
    let handle = app.clone();
    win.on_window_event(move |e| match e {
        WindowEvent::Moved(p) => moved(&handle, w, p.x, p.y),
        WindowEvent::Destroyed => {
            let slot = handle.state::<Overlay>();
            let slot = slot.of(w);
            slot.ready.store(false, Ordering::SeqCst);
            // A notice came as the window went: it needs a new one.
            if w == Widget::Notice && !slot.pending.lock().is_empty() {
                open(&handle, w);
            }
        }
        _ => {}
    });
    Ok(())
}

/// The window was moved (by hand, while it is not pinned): remember where, once it stops.
fn moved(app: &AppHandle, w: Widget, x: i32, y: i32) {
    {
        let st = app.state::<App>();
        let mut c = st.config.lock();
        let f = c.overlay.frame_mut(w);
        if f.pinned {
            return;
        }
        f.x = Some(x);
        f.y = Some(y);
    }
    let n = app
        .state::<Overlay>()
        .of(w)
        .moved
        .fetch_add(1, Ordering::SeqCst)
        + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if app.state::<Overlay>().of(w).moved.load(Ordering::SeqCst) == n {
            save(&app);
        }
    });
}

/// A notice (`shown`: as the page takes it) goes to the window, making it first if it is not there.
pub fn show(app: &AppHandle, shown: String) -> Result<(), String> {
    let w = Widget::Notice;
    let slot = app.state::<Overlay>();
    let slot = slot.of(w);
    if app.get_webview_window(w.label()).is_some() && slot.ready.load(Ordering::SeqCst) {
        let v = serde_json::from_str::<serde_json::Value>(&shown).map_err(|e| e.to_string())?;
        return app
            .emit_to(w.label(), "notify", v)
            .map_err(|e| e.to_string());
    }
    slot.pending.lock().push(shown);
    open(app, w);
    Ok(())
}

/// The latest of what a window shows (not a series of them), to the window if its page listens, else kept for it.
fn feed(app: &AppHandle, w: Widget, event: &str, data: &impl Serialize) {
    let slot = app.state::<Overlay>();
    let slot = slot.of(w);
    if slot.ready.load(Ordering::SeqCst) {
        let _ = app.emit_to(w.label(), event, data);
    } else if let Ok(j) = serde_json::to_string(data) {
        *slot.pending.lock() = vec![j];
    }
}

/// What the altering window shows: the progress as told (every character; the page picks), to its window if it is on.
pub fn progress(app: &AppHandle, p: &crate::progress::Progress) {
    if app
        .state::<App>()
        .config
        .lock()
        .overlay
        .on(Widget::Altering)
    {
        feed(app, Widget::Altering, "progress", p);
    }
}

/// What the minimap shows now (map.rs), to its window if there is one.
pub fn minimap(app: &AppHandle, view: &crate::map::MapView) {
    if app.state::<App>().config.lock().overlay.minimap.on {
        feed(app, Widget::Minimap, "minimap", view);
    }
}

/// One row of the ranking.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RankRow {
    /// Empty: not announced to us.
    pub name: String,
    pub job: Option<u32>,
    #[cfg_attr(test, ts(type = "number"))]
    pub total: u64,
    /// One of ours (our own character, or one marked by hand).
    pub mine: bool,
    pub pet: bool,
}

/// The ranking window's view (`ranking` event).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Ranking {
    /// The fight (`MeterView::id`).
    pub id: u32,
    pub duration: f64,
    pub dps: f64,
    #[cfg_attr(test, ts(type = "number"))]
    pub total: u64,
    pub rows: Vec<RankRow>,
}

/// The best `rows` of a fight, pets left out unless shown.
pub fn ranking(v: &mmk_meter::view::MeterView, rows: usize, pets: bool, own: &[String]) -> Ranking {
    use mmk_meter::view::Role;
    let mut all: Vec<&mmk_meter::view::ActorView> = v
        .actors
        .iter()
        .filter(|a| pets || a.kind != Role::Pet)
        .collect();
    all.sort_by(|a, b| b.total.cmp(&a.total));
    Ranking {
        id: v.id,
        duration: v.duration,
        dps: v.dps,
        total: v.total,
        rows: all
            .into_iter()
            .take(rows)
            .map(|a| RankRow {
                name: a.name.clone().unwrap_or_default(),
                job: a.job,
                total: a.total,
                mine: a.kind == Role::Me || a.name.as_ref().is_some_and(|n| own.contains(n)),
                pet: a.kind == Role::Pet,
            })
            .collect(),
    }
}

/// The fight going on, to the ranking window if it is on: at most a few times a second, and the last of a run goes out
/// as soon as the wait is over.
pub fn meter(app: &AppHandle, v: &mmk_meter::view::MeterView) {
    let (on, rows, pets, own) = {
        let st = app.state::<App>();
        let p = st.prefs.lock().clone().unwrap_or_default();
        let c = st.config.lock();
        (
            c.overlay.meter.on,
            c.overlay.meter.rows as usize,
            p.show_pets,
            p.self_names,
        )
    };
    if !on {
        return;
    }
    let r = ranking(v, rows, pets, &own);
    let offer = app
        .state::<Overlay>()
        .rank
        .lock()
        .offer(Instant::now(), RANK_EVERY, r);
    match offer {
        Offer::Send(r) => feed(app, Widget::Meter, "ranking", &r),
        Offer::Held(None) => {}
        Offer::Held(Some(wait)) => {
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(wait);
                let r = app.state::<Overlay>().rank.lock().flush(Instant::now());
                if let Some(r) = r {
                    feed(&app, Widget::Meter, "ranking", &r);
                }
            });
        }
    }
}

/// Notices for the window, by `Channel::Overlay`; none in quiet hours.
pub struct Notices(pub AppHandle);

impl Sink for Notices {
    fn channel(&self) -> Channel {
        Channel::Overlay
    }

    fn deliver(
        &self,
        n: &Notice,
        _devices: &HashMap<String, Device>,
        _targets: Option<&[String]>,
    ) -> Result<(), Undelivered> {
        if n.quiet || !n.channels.contains(&Channel::Overlay) {
            return Ok(());
        }
        let json = serde_json::to_string(n).map_err(Undelivered::whole)?;
        show(&self.0, crate::notice_for(&self.0, None, &json)).map_err(Undelivered::whole)
    }
}

/// The windows the settings ask for are there, the others are not; the scale is taken. At start, and as the settings
/// change.
pub fn apply(app: &AppHandle) {
    let st = app.state::<Overlay>();
    if !st.following.swap(true, Ordering::SeqCst) {
        follow(app.clone());
    }
    let on = app.state::<App>().config.lock().overlay.meter.on;
    st.meter_on.store(on, Ordering::Relaxed);
    for w in Widget::ALL {
        let open_now = app.get_webview_window(w.label());
        let wanted = match w {
            Widget::Notice => open_now.is_some(),
            _ => app.state::<App>().config.lock().overlay.on(w),
        };
        match (open_now, wanted) {
            (Some(win), true) => {
                let f = frame(app, w);
                let game = if f.pinned && f.rel_x.is_some() {
                    crate::gamewin::client()
                } else {
                    None
                };
                zoom(app, w, &win, zoom_for(&f, game));
                let _ = app.emit_to(w.label(), "overlay", ());
            }
            (Some(win), false) => {
                let _ = win.destroy();
            }
            (None, true) => open(app, w),
            (None, false) => {}
        }
    }
}

/// The page is up and listening: what came before it was, and later ones come as events.
#[tauri::command]
pub fn overlay_take(app: AppHandle, widget: Widget) -> Vec<String> {
    let st = app.state::<Overlay>();
    let slot = st.of(widget);
    let mut p = slot.pending.lock();
    slot.ready.store(true, Ordering::SeqCst);
    std::mem::take(&mut *p)
}

/// Open the window to place it: not pinned, with its handle.
#[tauri::command]
pub fn overlay_edit(app: AppHandle, widget: Widget) {
    {
        let st = app.state::<App>();
        let mut c = st.config.lock();
        if !c.overlay.on(widget) {
            return;
        }
        let f = c.overlay.frame_mut(widget);
        f.pinned = false;
        (f.rel_x, f.rel_y, f.ref_h) = (None, None, None);
    }
    save(&app);
    if let Some(win) = app.get_webview_window(widget.label()) {
        zoom(&app, widget, &win, zoom_for(&frame(&app, widget), None));
        let _ = win.set_ignore_cursor_events(false);
        let _ = win.show();
        let _ = app.emit_to(widget.label(), "overlay", ());
    } else {
        open(&app, widget);
    }
}

/// Pin the window where it is (`pinned`), or let it be moved again.
#[tauri::command]
pub fn overlay_pin(app: AppHandle, widget: Widget, pinned: bool) {
    let win = app.get_webview_window(widget.label());
    // Pinned while the game is there: remember the place against its window.
    let at = win.as_ref().and_then(|w| w.outer_position().ok());
    let game = if pinned {
        crate::gamewin::client()
    } else {
        None
    };
    {
        let st = app.state::<App>();
        let mut c = st.config.lock();
        let f = c.overlay.frame_mut(widget);
        f.pinned = pinned;
        match (at, game) {
            (Some(p), Some(g)) => {
                f.x = Some(p.x);
                f.y = Some(p.y);
                let (rx, ry, rh) = rel_of(p, g);
                (f.rel_x, f.rel_y, f.ref_h) = (Some(rx), Some(ry), Some(rh));
            }
            _ => {
                f.rel_x = None;
                f.rel_y = None;
                f.ref_h = None;
            }
        }
    }
    save(&app);
    if !pinned {
        // Free again: its own scale.
        if let Some(win) = &win {
            let f = frame(&app, widget);
            zoom(&app, widget, win, zoom_for(&f, None));
        }
    }
    if let Some(win) = win {
        let _ = win.set_ignore_cursor_events(pinned);
        let _ = app.emit_to(widget.label(), "overlay", ());
    }
}

/// The window's page needs this much room (css pixels, before the scale).
#[tauri::command]
pub fn overlay_fit(app: AppHandle, widget: Widget, width: f64, height: f64) {
    if let Some(win) = app.get_webview_window(widget.label()) {
        let (width, height) = (width.clamp(40.0, 1200.0), height.clamp(20.0, 1600.0));
        *app.state::<Overlay>().of(widget).fit.lock() = (width, height);
        let z = f64::from_bits(
            app.state::<Overlay>()
                .of(widget)
                .zoom
                .load(Ordering::SeqCst),
        );
        let s = if z > 0.0 {
            z
        } else {
            f64::from(frame(&app, widget).scale) / 100.0
        };
        let _ = win.set_size(tauri::LogicalSize::new(width * s, height * s));
    }
}

/// A pinned notice window with nothing to show goes (it comes back with the next notice).
#[tauri::command]
pub fn overlay_idle(app: AppHandle) {
    let w = Widget::Notice;
    if frame(&app, w).pinned
        && let Some(win) = app.get_webview_window(w.label())
    {
        app.state::<Overlay>()
            .of(w)
            .ready
            .store(false, Ordering::SeqCst);
        let _ = win.destroy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_out_of_range_is_brought_in() {
        let mut c = OverlayConfig::default();
        c.notice.scale = 10;
        c.notice_secs = 9999;
        let c = c.clamped();
        assert_eq!((c.notice.scale, c.notice_secs), (50, 300));
    }

    use crate::gamewin::Rect;
    use mmk_meter::view::{ActorView, MeterView, Role};

    fn game(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn pinned(rel: (f64, f64), ref_h: u32, scale: u32) -> OverlayFrame {
        OverlayFrame {
            pinned: true,
            scale,
            rel_x: Some(rel.0),
            rel_y: Some(rel.1),
            ref_h: Some(ref_h),
            ..OverlayFrame::default()
        }
    }

    #[test]
    fn saving_the_settings_keeps_where_every_window_is() {
        let mut now = OverlayConfig::default();
        for (i, w) in Widget::ALL.into_iter().enumerate() {
            let f = now.frame_mut(w);
            *f = pinned((0.25, 0.5), 900, 100);
            (f.x, f.y) = (Some(10 + i as i32), Some(20));
        }
        // A form loaded before: nothing placed, another scale, a setting changed.
        let mut form = OverlayConfig::default();
        for w in Widget::ALL {
            form.frame_mut(w).scale = 150;
        }
        form.meter.rows = 3;
        form.keep_placement_of(&now);
        for w in Widget::ALL {
            let f = form.frame(w);
            let n = now.frame(w);
            assert_eq!(f.scale, 150);
            assert_eq!(
                (f.x, f.y, f.pinned, f.rel_x, f.rel_y, f.ref_h),
                (n.x, n.y, n.pinned, n.rel_x, n.rel_y, n.ref_h)
            );
        }
        assert_eq!(form.meter.rows, 3);
    }

    #[test]
    fn every_widget_is_listed_in_its_place() {
        for (i, w) in Widget::ALL.into_iter().enumerate() {
            assert_eq!(w.index(), i);
            assert!(w.label().starts_with("ov-"));
        }
        assert_eq!(Overlay::default().slots.len(), Widget::ALL.len());
    }

    #[test]
    fn the_place_in_the_game_window_is_kept_and_found_again() {
        let g = game(100, 50, 1600, 900);
        let (rx, ry, rh) = rel_of(PhysicalPosition::new(1300, 140), g);
        assert_eq!((rx, ry, rh), (0.75, 0.1, 900));
        let f = pinned((rx, ry), rh, 100);
        assert_eq!(
            target_for(&f, Some(g)),
            Some(PhysicalPosition::new(1300, 140))
        );
        // The game window moved and grew: the window goes with it.
        let g2 = game(0, 0, 800, 450);
        assert_eq!(
            target_for(&f, Some(g2)),
            Some(PhysicalPosition::new(600, 45))
        );
    }

    #[test]
    fn a_window_not_pinned_or_not_tied_keeps_to_itself() {
        let g = game(0, 0, 1600, 900);
        let mut f = pinned((0.5, 0.5), 900, 100);
        f.pinned = false;
        assert_eq!(target_for(&f, Some(g)), None);
        assert_eq!(zoom_for(&f, Some(g)), 1.0);
        let mut f = pinned((0.5, 0.5), 900, 100);
        f.rel_x = None;
        assert_eq!(target_for(&f, Some(g)), None);
        // No game window: nowhere to put it, and its own size.
        let f = pinned((0.5, 0.5), 900, 150);
        assert_eq!(target_for(&f, None), None);
        assert_eq!(zoom_for(&f, None), 1.5);
    }

    #[test]
    fn a_window_of_the_games_view_goes_while_the_game_is_not_in_front() {
        use crate::gamewin::Look;
        let rect = Some(game(0, 0, 1600, 900));
        let front = Look { rect, front: true };
        let covered = Look { rect, front: false };
        let gone = Look {
            rect: None,
            front: false,
        };
        assert!(visible(true, &front));
        assert!(!visible(true, &covered));
        assert!(!visible(true, &gone));
        // The notices' window is for the user wherever they are.
        assert!(visible(false, &covered) && visible(false, &gone));
        // Which of the windows it is is the spec's.
        assert!(!Widget::Notice.spec().needs_game && Widget::Minimap.spec().needs_game);
    }

    #[test]
    fn the_rounds_are_logged_once_a_minute_with_their_cost() {
        let t0 = Instant::now();
        let mut r = Rounds::default();
        assert_eq!(r.add(t0, Duration::from_millis(2)), None);
        assert_eq!(
            r.add(t0 + Duration::from_secs(30), Duration::from_millis(4)),
            None
        );
        let line = r
            .add(t0 + Duration::from_secs(61), Duration::from_millis(6))
            .unwrap();
        assert!(
            line.contains("3 rounds")
                && line.contains("4.00 ms each")
                && line.contains("6.00 ms at most"),
            "{line}"
        );
        // And it starts over.
        assert_eq!(
            r.add(t0 + Duration::from_secs(62), Duration::from_millis(1)),
            None
        );
    }

    #[test]
    fn the_zoom_follows_the_game_windows_height() {
        let f = pinned((0.1, 0.1), 900, 120);
        assert_eq!(zoom_for(&f, Some(game(0, 0, 1600, 900))), 1.2);
        assert_eq!(zoom_for(&f, Some(game(0, 0, 800, 450))), 0.6);
        assert_eq!(zoom_for(&f, Some(game(0, 0, 3200, 1800))), 2.4);
        // A tiny or huge window does not make it unreadable or wild.
        assert_eq!(zoom_for(&f, Some(game(0, 0, 10, 10))), 0.3);
        assert_eq!(zoom_for(&f, Some(game(0, 0, 9000, 9000))), 4.0);
    }

    #[test]
    fn the_gate_lets_one_through_and_keeps_the_last_for_after() {
        let t0 = Instant::now();
        let every = Duration::from_millis(200);
        let mut g = Gate::default();
        assert_eq!(g.offer(t0, every, 1), Offer::Send(1));
        // Within the wait: held, and a flush asked for once.
        assert_eq!(
            g.offer(t0 + Duration::from_millis(50), every, 2),
            Offer::Held(Some(Duration::from_millis(150)))
        );
        assert_eq!(
            g.offer(t0 + Duration::from_millis(80), every, 3),
            Offer::Held(None)
        );
        // The last one is the one that goes out.
        assert_eq!(g.flush(t0 + Duration::from_millis(200)), Some(3));
        assert_eq!(g.flush(t0 + Duration::from_millis(210)), None);
        // After the wait, the next goes at once.
        assert_eq!(
            g.offer(t0 + Duration::from_millis(500), every, 4),
            Offer::Send(4)
        );
    }

    fn actor(id: u64, name: &str, kind: Role, total: u64) -> ActorView {
        ActorView {
            id,
            name: Some(name.into()),
            kind,
            job: None,
            npc: None,
            companion: None,
            pet: None,
            total,
            hits: 0,
            crits: 0,
            powerful: 0,
            rapid: 0,
            double: 0,
            max_hit: 0,
            dps: 0.0,
            share: 0.0,
            active: 0.0,
            skills: vec![],
            skills_left_out: 0,
            targets: vec![],
            targets_left_out: 0,
            timeline: vec![],
            casts: vec![],
            casts_left_out: 0,
            hit_timeline: vec![],
        }
    }

    fn fight(actors: Vec<ActorView>) -> MeterView {
        MeterView {
            id: 7,
            start: 0.0,
            duration: 10.0,
            total: actors.iter().map(|a| a.total).sum(),
            hits: 0,
            crits: 0,
            dps: 5.0,
            actor_count: actors.len(),
            step: 1.0,
            timeline: vec![],
            hit_timeline: vec![],
            actors,
            zone: None,
            breaks: vec![],
            breaks_left_out: 0,
            personal_only: false,
        }
    }

    #[test]
    fn the_ranking_is_the_best_first_with_pets_and_ours_marked() {
        let v = fight(vec![
            actor(1, "A", Role::Player, 100),
            actor(2, "Me", Role::Me, 300),
            actor(3, "Pet", Role::Pet, 500),
            actor(4, "Friend", Role::Player, 200),
        ]);
        let own = vec!["Friend".to_string()];
        let r = ranking(&v, 10, false, &own);
        let names: Vec<_> = r.rows.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Me", "Friend", "A"]);
        assert_eq!(
            r.rows.iter().map(|x| x.mine).collect::<Vec<_>>(),
            [true, true, false]
        );
        // Pets shown: they count, and are marked.
        let r = ranking(&v, 2, true, &own);
        assert_eq!(r.rows.len(), 2);
        assert!(r.rows[0].pet && r.rows[0].name == "Pet");
        assert_eq!((r.id, r.total), (7, 1100));
    }
}
