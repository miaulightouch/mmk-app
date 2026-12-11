//! The floating panels over the game: one window (`STAGE`, transparent, no frame, above other windows, not in the
//! taskbar, never taking the keyboard) over the game's drawing area, showing one page of the UI
//! (`#/overlay/stage`, src/overlay/StageApp.vue) with every panel on it.
//!
//! The window lets the mouse through to the game, except where the page says a panel takes it (`overlay_hits`): a panel
//! being placed (`OverlayFrame::pinned` false: a handle to drag it by, a button to pin it), and what a pinned panel
//! marks as clickable. Whether the mouse goes through is the whole window's (`set_ignore_cursor_events`), so a watcher
//! (`watch`) looks where the cursor is every `CURSOR_EVERY` and sets it; with the settings' mouse hook on
//! (`OverlayConfig::mouse_hook`), it is also set as each mouse event comes, before the system picks the window the
//! event goes to (`hook`). A panel's place is kept against the
//! game's drawing area (`OverlayFrame::rel_x`), so it can only be inside it; the window follows the game's once a
//! frame (`OverlayConfig::fps`), and what the panels show goes to the page at most once a frame. With no game window the window covers the main screen, for the notices.
//!
//! The window is there while the settings ask for a panel, or while a notice has something to show.
use crate::notify::{Channel, Device, Notice, Sink, Undelivered};
use crate::{App, save_config};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// The one window of the panels.
const STAGE: &str = "ov-stage";
const PAGE: &str = "index.html#/overlay/stage";
/// How often the cursor is looked at, to let the mouse through or not.
const CURSOR_EVERY: Duration = Duration::from_millis(16);

/// The panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Widget {
    Notice,
    Minimap,
    Meter,
    Altering,
}

impl Widget {
    /// Every panel, in the order of `index` (a test holds them to it: a new one is listed here and in the config's
    /// `frame`/`frame_mut`/`on`, which the compiler checks).
    const ALL: [Widget; 4] = [
        Widget::Notice,
        Widget::Minimap,
        Widget::Meter,
        Widget::Altering,
    ];

    fn index(self) -> usize {
        self as usize
    }
}

/// Where a panel is and how it is held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OverlayFrame {
    /// No handle; the mouse goes through it but for what it marks as clickable.
    pub pinned: bool,
    /// Size, percent (at the game's height of `ref_h`).
    pub scale: u32,
    /// Its top left corner in the game's drawing area, as fractions of its width and height; none: not placed yet
    /// (the page puts it in its corner).
    pub rel_x: Option<f64>,
    pub rel_y: Option<f64>,
    /// The drawing area's height (pixels) when it was placed: the panel grows and shrinks with it.
    pub ref_h: Option<u32>,
}

impl Default for OverlayFrame {
    fn default() -> Self {
        Self {
            pinned: false,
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
        self.rel_x = self.rel_x.map(|v| v.clamp(0.0, 1.0));
        self.rel_y = self.rel_y.map(|v| v.clamp(0.0, 1.0));
        self
    }
}

/// How often the panels are redrawn: what they show goes to the page at most this often, and the window follows the
/// game's at this rate (Miau 2026-12-10: over the game, the panels' rate matters as much as the game's own).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum Fps {
    #[serde(rename = "10")]
    F10,
    #[serde(rename = "15")]
    F15,
    #[serde(rename = "30")]
    F30,
    #[serde(rename = "60")]
    F60,
}

impl Fps {
    pub fn per_second(self) -> u32 {
        match self {
            Fps::F10 => 10,
            Fps::F15 => 15,
            Fps::F30 => 30,
            Fps::F60 => 60,
        }
    }

    /// The time between two frames.
    pub fn every(self) -> Duration {
        Duration::from_secs(1) / self.per_second()
    }
}

/// The floating windows' settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct OverlayConfig {
    /// The panels' rate.
    pub fps: Fps,
    pub notice: OverlayFrame,
    /// Seconds a notice stays (0: until closed).
    pub notice_secs: u32,
    pub minimap: MinimapConfig,
    pub meter: MeterConfig,
    pub altering: AlteringConfig,
    /// Let the mouse through or not by a low level mouse hook (`hook`), as each mouse event comes, so that a click made
    /// at once on a panel is not lost to the game. Off unless asked (Miau 2026-12-11): what the game's anti-cheat makes
    /// of a hook on every mouse event is unknown. Off, the cursor watcher alone sets it, every `CURSOR_EVERY`.
    pub mouse_hook: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            // PM 2026-12-10: 30 until the game's frame rate is measured with each.
            fps: Fps::F30,
            notice: OverlayFrame::default(),
            notice_secs: 8,
            minimap: MinimapConfig::default(),
            meter: MeterConfig::default(),
            altering: AlteringConfig::default(),
            mouse_hook: false,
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

    /// What the panels themselves set (where they are, whether they are pinned) is `now`'s, whatever a settings form
    /// that was loaded earlier holds; the rest (the scale…) is this one's. Every panel there is, by `Widget::ALL`.
    pub fn keep_placement_of(&mut self, now: &OverlayConfig) {
        for w in Widget::ALL {
            let (f, n) = (self.frame_mut(w), now.frame(w));
            f.pinned = n.pinned;
            (f.rel_x, f.rel_y, f.ref_h) = (n.rel_x, n.rel_y, n.ref_h);
        }
    }

    /// The panel is asked for by the settings (the notices' shows as a notice comes, so it always is).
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
    /// Shown only while a fight is going on (the engine's `in_combat`).
    pub combat_only: bool,
}

impl Default for MeterConfig {
    fn default() -> Self {
        Self {
            on: false,
            frame: OverlayFrame::default(),
            rows: 6,
            opacity: 90,
            combat_only: false,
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

/// What one panel holds in the running app.
#[derive(Default)]
struct Slot {
    /// Its part of the page is listening (it asked for what came before: `overlay_take`).
    ready: AtomicBool,
    /// What came while it was not: notices (each), or the latest of the others (one).
    pending: Mutex<Vec<String>>,
    /// What it shows waiting to go out (not the notices'; see `Gate`).
    gate: Mutex<Gate<(&'static str, serde_json::Value)>>,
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

/// Where the window is and what of it takes the mouse, as the cursor watcher needs it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Hits {
    /// The window's top left corner on the desktop (pixels) and its pixels per css pixel.
    origin: (i32, i32),
    scale: f64,
    /// What takes the mouse: x, y, width, height in the page (css pixels).
    rects: Vec<[f64; 4]>,
    /// A panel is being dragged: the window takes the mouse wherever the cursor is, so that the drag is not lost to the
    /// game when the cursor runs ahead of the panel.
    hold: bool,
}

impl Hits {
    /// The window takes the mouse with the cursor at `p` (desktop pixels).
    fn takes(&self, p: (i32, i32)) -> bool {
        if self.hold {
            return true;
        }
        if self.scale <= 0.0 {
            return false;
        }
        let x = f64::from(p.0 - self.origin.0) / self.scale;
        let y = f64::from(p.1 - self.origin.1) / self.scale;
        self.rects
            .iter()
            .any(|r| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3])
    }
}

/// What the panels hold in the running app.
#[derive(Default)]
pub struct Overlay {
    slots: [Slot; Widget::ALL.len()],
    /// The settings ask for the ranking (read by the engine for every packet, so not behind the config lock).
    meter_on: AtomicBool,
    /// A notice is shown (or the notices' panel is being placed): the window must be there for it.
    notice_on: AtomicBool,
    /// The window is being made, in another thread now.
    opening: AtomicBool,
    /// The follower of the game window and the cursor watcher are running.
    watching: AtomicBool,
    /// Where the window is and what of it takes the mouse.
    hits: Mutex<Hits>,
    /// The window takes the mouse now (what the cursor watcher last set).
    taking: AtomicBool,
    /// The game is in front, and the window's height (pixels): what the page was last told (`stage` event).
    front: AtomicBool,
    height: AtomicU32,
    /// A fight is going on: what the page was last told.
    combat: AtomicBool,
    /// The height the page was last told.
    told_h: AtomicU32,
}

impl Overlay {
    fn of(&self, w: Widget) -> &Slot {
        &self.slots[w.index()]
    }
}

/// What the page is told of the game (`stage` event, and `overlay_stage`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct StageView {
    /// The game is in front: the panels that show the game's view are shown (a notice is for the user wherever they are,
    /// and a panel being placed is shown so it can be).
    pub front: bool,
    /// The window's height (pixels): the panels grow and shrink with it. The page's own height in css pixels is
    /// rounded, so it cannot tell this exactly.
    pub height: u32,
    /// A fight is going on (the engine's status, `in_combat`): a panel set to show only then (`MeterConfig::combat_only`)
    /// goes when it is over.
    pub combat: bool,
}

/// Where the window goes: on the game's drawing area, or with no game window the main screen (for the notices).
fn stage_rect(
    look: &crate::gamewin::Look,
    screen: Option<crate::gamewin::Rect>,
) -> Option<crate::gamewin::Rect> {
    look.rect.or(screen)
}

/// The main screen (pixels).
fn screen(app: &AppHandle) -> Option<crate::gamewin::Rect> {
    let m = app.primary_monitor().ok()??;
    Some(crate::gamewin::Rect {
        x: m.position().x,
        y: m.position().y,
        w: m.size().width as i32,
        h: m.size().height as i32,
    })
}

/// The window is asked for: a panel is on, or a notice is shown.
fn wanted(app: &AppHandle) -> bool {
    let st = app.state::<App>();
    let on = {
        let o = &st.config.lock().overlay;
        o.minimap.on || o.meter.on || o.altering.on
    };
    on || app.state::<Overlay>().notice_on.load(Ordering::SeqCst)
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

/// Put the window on the game's drawing area, and tell the page whether the game is in front.
fn place(app: &AppHandle, win: &tauri::WebviewWindow, look: &crate::gamewin::Look) {
    if let Some(r) = stage_rect(look, screen(app)) {
        let at = tauri::PhysicalPosition::new(r.x, r.y);
        let size = tauri::PhysicalSize::new(r.w.max(1) as u32, r.h.max(1) as u32);
        if win.outer_position().is_ok_and(|p| p != at) {
            let _ = win.set_position(at);
        }
        if win.inner_size().is_ok_and(|s| s != size) {
            let _ = win.set_size(size);
        }
        let scale = win.scale_factor().unwrap_or(1.0);
        let st = app.state::<Overlay>();
        let mut h = st.hits.lock();
        (h.origin, h.scale) = ((r.x, r.y), scale);
        st.height.store(r.h.max(1) as u32, Ordering::SeqCst);
    }
    let combat = app.state::<App>().engine.status.lock().in_combat;
    let st = app.state::<Overlay>();
    let view = StageView {
        front: look.shows_game(),
        height: st.height.load(Ordering::SeqCst),
        combat,
    };
    let was = StageView {
        front: st.front.swap(view.front, Ordering::SeqCst),
        height: st.told_h.swap(view.height, Ordering::SeqCst),
        combat: st.combat.swap(view.combat, Ordering::SeqCst),
    };
    if was != view
        && let Err(e) = app.emit_to(STAGE, "stage", view)
    {
        crate::log::warn(format_args!("overlay: stage: {e}"));
    }
}

/// Keep the window on the game window, and let the mouse through where no panel takes it; while the app runs. The
/// cursor watcher here sets it through the window library. With the mouse hook in (`hook`), which sets the window's
/// style as each mouse event comes, the watcher still keeps the library's record in step: the library writes the style
/// from that record whenever it changes one of the window's.
fn watch(app: AppHandle) {
    let follower = app.clone();
    std::thread::spawn(move || {
        let app = follower;
        let mut rounds = Rounds::default();
        loop {
            std::thread::sleep(frame(&app));
            let Some(win) = app.get_webview_window(STAGE) else {
                continue;
            };
            let began = Instant::now();
            place(&app, &win, &crate::gamewin::look());
            if let Some(line) = rounds.add(Instant::now(), began.elapsed()) {
                crate::log::info(format_args!("{line}"));
            }
        }
    });
    std::thread::spawn(move || {
        // A failure is logged once until it works again (the watcher tries every look).
        let mut failing = false;
        loop {
            std::thread::sleep(CURSOR_EVERY);
            let Some(win) = app.get_webview_window(STAGE) else {
                continue;
            };
            let Some(p) = crate::gamewin::cursor() else {
                continue;
            };
            let st = app.state::<Overlay>();
            let takes = st.hits.lock().takes(p);
            if st.taking.swap(takes, Ordering::SeqCst) != takes {
                match win.set_ignore_cursor_events(!takes) {
                    Ok(()) => failing = false,
                    Err(e) => {
                        // Not set: try again on the next look.
                        st.taking.store(!takes, Ordering::SeqCst);
                        if !std::mem::replace(&mut failing, true) {
                            crate::log::warn(format_args!(
                                "overlay: letting the mouse through: {e}"
                            ));
                        }
                    }
                }
            }
        }
    });
}

/// The mouse let through or not as each mouse event comes. The cursor watcher alone looks every `CURSOR_EVERY` and asks
/// the window library to set it on the main thread after that: a click within that time of the cursor coming onto a
/// panel went to the game (1 in 10 clicks made at once, in the 12/10 measurement on the test machine). A low level mouse
/// hook is called with each mouse event "about to be posted into a thread input queue" (Microsoft's documentation of
/// `LowLevelMouseProc`). That the window the event goes to is picked after the hook returns, so that the style set in
/// it holds for that same event, is inferred from this and not yet measured on Windows.
///
/// The hook is put in on the app's main thread, the one that runs the window's messages: the hook is called on the
/// thread that put it in, and setting a window's style from its own thread does not wait on another thread. What it
/// needs is kept in that thread's `ON`, since a hook's procedure is given nothing of its own.
mod hook {
    use super::Overlay;
    use std::cell::RefCell;
    use tauri::{AppHandle, Manager};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GWL_EXSTYLE, GetWindowLongPtrW, HC_ACTION, HHOOK, MSLLHOOKSTRUCT,
        SetWindowLongPtrW, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WS_EX_LAYERED,
        WS_EX_TRANSPARENT,
    };

    /// The window's extended style `ex` with the mouse let through or not: the two bits the window library sets for it
    /// (tao `WindowFlags::IGNORE_CURSOR_EVENT`), so that the hook and the library set the same thing.
    pub(super) fn style(ex: u32, through: bool) -> u32 {
        const BITS: u32 = WS_EX_TRANSPARENT | WS_EX_LAYERED;
        if through { ex | BITS } else { ex & !BITS }
    }

    struct On {
        app: AppHandle,
        hwnd: HWND,
        hook: HHOOK,
    }

    thread_local! {
        /// The hook in and the window it sets, on the main thread (the only one that puts it in, takes it out, and is
        /// called with it).
        static ON: RefCell<Option<On>> = const { RefCell::new(None) };
    }

    /// Put the hook in for the window `hwnd` (once: a window made again only changes the window).
    pub(super) fn start(app: &AppHandle, hwnd: isize) {
        let a = app.clone();
        if let Err(e) = app.run_on_main_thread(move || install(a, hwnd as HWND)) {
            crate::log::warn(format_args!("overlay: mouse hook: {e}"));
        }
    }

    /// Take the hook out (the window is gone).
    pub(super) fn stop(app: &AppHandle) {
        if let Err(e) = app.run_on_main_thread(remove) {
            crate::log::warn(format_args!("overlay: mouse hook: {e}"));
        }
    }

    fn install(app: AppHandle, hwnd: HWND) {
        let had = ON.with(|on| on.borrow_mut().as_mut().map(|o| o.hwnd = hwnd).is_some());
        if had {
            return;
        }
        // SAFETY: `each` is a plain function for the whole run; no module handle is needed for a low level hook of
        // this process's own code.
        let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(each), std::ptr::null_mut(), 0) };
        if hook.is_null() {
            crate::log::warn(format_args!(
                "overlay: mouse hook: {} (the cursor watcher sets the mouse alone)",
                std::io::Error::last_os_error()
            ));
            return;
        }
        crate::log::info(format_args!("overlay: mouse hook in"));
        ON.with(|on| *on.borrow_mut() = Some(On { app, hwnd, hook }));
    }

    fn remove() {
        // Taken out of `ON` before the call, so that no borrow is held across it.
        let Some(o) = ON.with(|on| on.borrow_mut().take()) else {
            return;
        };
        // SAFETY: a hook this thread put in and has not taken out.
        if unsafe { UnhookWindowsHookEx(o.hook) } != 0 {
            crate::log::info(format_args!("overlay: mouse hook out"));
        } else {
            crate::log::warn(format_args!(
                "overlay: mouse hook: {}",
                std::io::Error::last_os_error()
            ));
        }
    }

    unsafe extern "system" fn each(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            // SAFETY: with HC_ACTION, `lparam` is the event's MSLLHOOKSTRUCT, alive for this call.
            let m = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
            ON.with(|on| {
                if let Some(o) = on.borrow().as_ref() {
                    o.set((m.pt.x, m.pt.y));
                }
            });
        }
        // SAFETY: passes the event on unchanged.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    impl On {
        /// Let the mouse through or not for the cursor at `p`, if the window is not set so already.
        fn set(&self, p: (i32, i32)) {
            let takes = self.app.state::<Overlay>().hits.lock().takes(p);
            // SAFETY: the window's own thread reads and writes its style; a window gone gives 0 and the write fails.
            unsafe {
                let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
                let want = style(ex, !takes);
                if want != ex {
                    SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, want as isize);
                }
            }
        }
    }
}

/// The mouse hook is in for the window while the settings ask for it (`OverlayConfig::mouse_hook`), and out otherwise.
fn set_hook(app: &AppHandle, win: &tauri::WebviewWindow) {
    if !app.state::<App>().config.lock().overlay.mouse_hook {
        hook::stop(app);
        return;
    }
    match win.hwnd() {
        Ok(h) => hook::start(app, h.0 as isize),
        Err(e) => crate::log::warn(format_args!(
            "overlay: no window handle for the mouse hook: {e}"
        )),
    }
}

fn save(app: &AppHandle) {
    let st = app.state::<App>();
    if let Err(e) = save_config(&st) {
        crate::log::warn(format_args!("overlay: could not save the settings: {e}"));
    }
}

/// Make the window, in another thread (a window made inside a command of the window's own can hang).
fn open(app: &AppHandle) {
    let st = app.state::<Overlay>();
    if st.opening.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = build(&app) {
            crate::log::warn(format_args!("overlay: window: {e}"));
        }
        app.state::<Overlay>()
            .opening
            .store(false, Ordering::SeqCst);
    });
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    if app.get_webview_window(STAGE).is_some() {
        return Ok(());
    }
    let st = app.state::<Overlay>();
    for s in &st.slots {
        s.ready.store(false, Ordering::SeqCst);
    }
    *st.hits.lock() = Hits::default();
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
    let win = WebviewWindowBuilder::new(app, STAGE, WebviewUrl::App(PAGE.into()))
        .title("MMK")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        // Clicking a panel must not take the keyboard from the game.
        .focusable(false)
        .visible(false)
        .additional_browser_args(&crate::browser_args(&base, gpu))
        .build()?;
    // Nothing takes the mouse until the page says what does.
    if let Err(e) = win.set_ignore_cursor_events(true) {
        crate::log::warn(format_args!("overlay: letting the mouse through: {e}"));
    }
    st.taking.store(false, Ordering::SeqCst);
    set_hook(app, &win);
    place(app, &win, &crate::gamewin::look());
    let _ = win.show();
    let handle = app.clone();
    win.on_window_event(move |e| {
        if let WindowEvent::Destroyed = e {
            hook::stop(&handle);
            let st = handle.state::<Overlay>();
            for s in &st.slots {
                s.ready.store(false, Ordering::SeqCst);
            }
            // A notice came as the window went: it needs a new one.
            if !st.of(Widget::Notice).pending.lock().is_empty() {
                open(&handle);
            }
        }
    });
    Ok(())
}

/// A notice (`shown`: as the page takes it) goes to its panel, making the window first if it is not there.
pub fn show(app: &AppHandle, shown: String) -> Result<(), String> {
    let st = app.state::<Overlay>();
    st.notice_on.store(true, Ordering::SeqCst);
    let slot = st.of(Widget::Notice);
    if app.get_webview_window(STAGE).is_some() && slot.ready.load(Ordering::SeqCst) {
        let v = serde_json::from_str::<serde_json::Value>(&shown).map_err(|e| e.to_string())?;
        return app.emit_to(STAGE, "notify", v).map_err(|e| e.to_string());
    }
    slot.pending.lock().push(shown);
    open(app);
    Ok(())
}

/// The time between two of the panels' frames, as the settings ask.
fn frame(app: &AppHandle) -> Duration {
    app.state::<App>().config.lock().overlay.fps.every()
}

/// The latest of what a panel shows (not a series of them): to the page at most once a frame, the last of a run as
/// soon as the frame is over (`Gate`).
fn feed(app: &AppHandle, w: Widget, event: &'static str, data: &impl Serialize) {
    let v = match serde_json::to_value(data) {
        Ok(v) => v,
        Err(e) => {
            crate::log::warn(format_args!("overlay: {event}: {e}"));
            return;
        }
    };
    let every = frame(app);
    let offer = app
        .state::<Overlay>()
        .of(w)
        .gate
        .lock()
        .offer(Instant::now(), every, (event, v));
    match offer {
        Offer::Send((event, v)) => deliver(app, w, event, v),
        Offer::Held(None) => {}
        Offer::Held(Some(wait)) => {
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(wait);
                let held = app
                    .state::<Overlay>()
                    .of(w)
                    .gate
                    .lock()
                    .flush(Instant::now());
                if let Some((event, v)) = held {
                    deliver(&app, w, event, v);
                }
            });
        }
    }
}

/// To the page if the panel listens, else kept for it (the latest only).
fn deliver(app: &AppHandle, w: Widget, event: &str, v: serde_json::Value) {
    let slot = app.state::<Overlay>();
    let slot = slot.of(w);
    if slot.ready.load(Ordering::SeqCst) {
        if let Err(e) = app.emit_to(STAGE, event, v) {
            crate::log::warn(format_args!("overlay: {event}: {e}"));
        }
    } else {
        *slot.pending.lock() = vec![v.to_string()];
    }
}

/// What the altering window shows: the progress as told (every character; the page picks), to its panel if it is on.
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

/// What the minimap shows now (map.rs), to its panel if it is on.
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

/// The ranking panel's view (`ranking` event).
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
    all.sort_by_key(|a| std::cmp::Reverse(a.total));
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

/// The fight going on, to the ranking panel if it is on (once a frame at most: `feed`).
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
    feed(app, Widget::Meter, "ranking", &ranking(v, rows, pets, &own));
}

/// Notices for their panel, by `Channel::Overlay`; none in quiet hours.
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

/// The window is there while it is asked for, and the page reads the settings again. At start, and as the settings
/// change.
pub fn apply(app: &AppHandle) {
    let st = app.state::<Overlay>();
    if !st.watching.swap(true, Ordering::SeqCst) {
        watch(app.clone());
    }
    let on = app.state::<App>().config.lock().overlay.meter.on;
    st.meter_on.store(on, Ordering::Relaxed);
    match (app.get_webview_window(STAGE), wanted(app)) {
        (Some(win), true) => {
            set_hook(app, &win);
            let _ = app.emit_to(STAGE, "overlay", ());
        }
        (Some(win), false) => {
            let _ = win.destroy();
        }
        (None, true) => open(app),
        (None, false) => {}
    }
}

/// The panel's part of the page is up and listening: what came before it was, and later ones come as events.
#[tauri::command]
pub fn overlay_take(app: AppHandle, widget: Widget) -> Vec<String> {
    let st = app.state::<Overlay>();
    let slot = st.of(widget);
    let mut p = slot.pending.lock();
    slot.ready.store(true, Ordering::SeqCst);
    std::mem::take(&mut *p)
}

/// What the page is told of the game when it starts (later: `stage` events).
#[tauri::command]
pub fn overlay_stage(app: AppHandle) -> StageView {
    let st = app.state::<Overlay>();
    StageView {
        front: st.front.load(Ordering::SeqCst),
        height: st.told_h.load(Ordering::SeqCst),
        combat: st.combat.load(Ordering::SeqCst),
    }
}

/// Show the panel to place it: not pinned, with its handle.
#[tauri::command]
pub fn overlay_edit(app: AppHandle, widget: Widget) {
    {
        let st = app.state::<App>();
        let mut c = st.config.lock();
        if !c.overlay.on(widget) {
            return;
        }
        c.overlay.frame_mut(widget).pinned = false;
    }
    if widget == Widget::Notice {
        app.state::<Overlay>()
            .notice_on
            .store(true, Ordering::SeqCst);
    }
    save(&app);
    apply(&app);
}

/// The panel was put here (dragged, or pinned where it is): `rel_x`/`rel_y` in the game's drawing area, which was
/// `ref_h` pixels high.
#[tauri::command]
pub fn overlay_place(
    app: AppHandle,
    widget: Widget,
    pinned: bool,
    rel_x: f64,
    rel_y: f64,
    ref_h: u32,
) {
    {
        let st = app.state::<App>();
        let mut c = st.config.lock();
        let f = c.overlay.frame_mut(widget);
        *f = OverlayFrame {
            pinned,
            rel_x: Some(rel_x),
            rel_y: Some(rel_y),
            ref_h: Some(ref_h.max(1)),
            ..f.clone()
        }
        .clamped();
    }
    save(&app);
    let _ = app.emit_to(STAGE, "overlay", ());
}

/// What of the page takes the mouse now (css pixels: x, y, width, height), and whether a panel is being dragged.
#[tauri::command]
pub fn overlay_hits(app: AppHandle, rects: Vec<[f64; 4]>, hold: bool) {
    let st = app.state::<Overlay>();
    let n = rects.len();
    // Swapped under the lock, logged after it: the mouse hook waits on this lock with every mouse event.
    let changed = {
        let mut h = st.hits.lock();
        let changed = h.rects.len() != n || h.hold != hold;
        (h.rects, h.hold) = (rects, hold);
        changed
    };
    // How many parts take the mouse, as it changes (not every move of a drag): to tell when the page said so.
    if changed {
        crate::log::info(format_args!(
            "overlay: {n} part(s) take the mouse{}",
            if hold { ", a panel is dragged" } else { "" }
        ));
    }
}

/// A pinned notices' panel has nothing to show: the window goes if no other panel needs it.
#[tauri::command]
pub fn overlay_idle(app: AppHandle) {
    if !app
        .state::<App>()
        .config
        .lock()
        .overlay
        .frame(Widget::Notice)
        .pinned
    {
        return;
    }
    app.state::<Overlay>()
        .notice_on
        .store(false, Ordering::SeqCst);
    apply(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_out_of_range_is_brought_in() {
        let mut c = OverlayConfig::default();
        c.notice.scale = 10;
        c.notice.rel_x = Some(1.5);
        c.notice_secs = 9999;
        let c = c.clamped();
        assert_eq!((c.notice.scale, c.notice_secs), (50, 300));
        assert_eq!(c.notice.rel_x, Some(1.0));
    }

    #[test]
    fn the_rates_are_what_they_say() {
        let every = |f: Fps| f.every().as_secs_f64();
        assert!((every(Fps::F10) - 0.1).abs() < 1e-9);
        assert!((every(Fps::F60) - 1.0 / 60.0).abs() < 1e-9);
        for (f, s) in [
            (Fps::F10, "10"),
            (Fps::F15, "15"),
            (Fps::F30, "30"),
            (Fps::F60, "60"),
        ] {
            assert_eq!(serde_json::to_value(f).unwrap(), serde_json::json!(s));
            assert_eq!(f.per_second().to_string(), s);
        }
        assert_eq!(OverlayConfig::default().fps, Fps::F30);
        assert!(serde_json::from_value::<Fps>(serde_json::json!("20")).is_err());
    }

    use crate::gamewin::{Look, Rect};
    use mmk_meter::view::{ActorView, MeterView, Role};

    fn game(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn saving_the_settings_keeps_where_every_panel_is() {
        let mut now = OverlayConfig::default();
        for (i, w) in Widget::ALL.into_iter().enumerate() {
            let f = now.frame_mut(w);
            (f.pinned, f.rel_x, f.rel_y, f.ref_h) =
                (true, Some(0.1 * i as f64), Some(0.5), Some(900));
        }
        // A form loaded before: nothing placed, another scale, a setting changed.
        let mut form = OverlayConfig::default();
        for w in Widget::ALL {
            form.frame_mut(w).scale = 150;
        }
        form.meter.rows = 3;
        form.keep_placement_of(&now);
        for w in Widget::ALL {
            let (f, n) = (form.frame(w), now.frame(w));
            assert_eq!(f.scale, 150);
            assert_eq!(
                (f.pinned, f.rel_x, f.rel_y, f.ref_h),
                (n.pinned, n.rel_x, n.rel_y, n.ref_h)
            );
        }
        assert_eq!(form.meter.rows, 3);
    }

    #[test]
    fn every_panel_is_listed_in_its_place() {
        for (i, w) in Widget::ALL.into_iter().enumerate() {
            assert_eq!(w.index(), i);
        }
        assert_eq!(Overlay::default().slots.len(), Widget::ALL.len());
    }

    #[test]
    fn the_window_covers_the_game_or_else_the_screen() {
        let g = game(100, 50, 1600, 900);
        let s = game(0, 0, 2560, 1440);
        let on = Look {
            rect: Some(g),
            front: false,
        };
        assert_eq!(stage_rect(&on, Some(s)), Some(g));
        let gone = Look {
            rect: None,
            front: false,
        };
        assert_eq!(stage_rect(&gone, Some(s)), Some(s));
        assert_eq!(stage_rect(&gone, None), None);
    }

    #[test]
    fn the_mouse_hook_is_off_unless_asked() {
        assert!(!OverlayConfig::default().mouse_hook);
        // Kept as set.
        let on = OverlayConfig {
            mouse_hook: true,
            ..OverlayConfig::default()
        };
        assert!(on.clamped().mouse_hook);
    }

    #[test]
    fn the_hook_sets_the_same_two_bits_as_the_window_library() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
        };
        let other = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let through = other | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        assert_eq!(hook::style(other, true), through);
        assert_eq!(hook::style(through, false), other);
        // Set again, nothing changes; the window's other bits are kept either way.
        assert_eq!(hook::style(through, true), through);
        assert_eq!(hook::style(other, false), other);
        // Half set (the library or the hook wrote one of them alone): both end up set, or both cleared.
        assert_eq!(hook::style(other | WS_EX_LAYERED, true), through);
        assert_eq!(hook::style(other | WS_EX_TRANSPARENT, false), other);
    }

    #[test]
    fn the_mouse_is_taken_only_over_what_says_so() {
        // The window at (100, 50) on a screen of 1.5 pixels per css pixel; a panel at css (10, 20), 200 x 100.
        let mut h = Hits {
            origin: (100, 50),
            scale: 1.5,
            rects: vec![[10.0, 20.0, 200.0, 100.0]],
            hold: false,
        };
        // Its corners, in desktop pixels: (115, 80) to (415, 230), the far edges out.
        assert!(h.takes((115, 80)));
        assert!(h.takes((414, 229)));
        assert!(!h.takes((114, 80)));
        assert!(!h.takes((415, 100)));
        assert!(!h.takes((200, 230)));
        // Nothing to take: the mouse goes through everywhere.
        h.rects.clear();
        assert!(!h.takes((200, 100)));
        // A drag holds it wherever the cursor is.
        h.hold = true;
        assert!(h.takes((5000, 5000)));
        // Not placed yet: nothing taken.
        assert!(!Hits::default().takes((0, 0)));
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
