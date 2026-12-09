//! Floating windows over the game. Each is a window of its own (transparent, no frame, above other windows, not in the
//! taskbar) showing a page of the UI (`#/overlay/<name>`, src/overlay/).
//!
//! A window is either being placed (`OverlayFrame::pinned` false: a handle to drag it by, a button to pin it, it takes the
//! mouse) or pinned (no handle, the mouse goes through it to the game). A pinned window is open only while it has
//! something to show.
//!
//! Three windows so far: the notices' (`Channel::Overlay`: the `Sink` here hands each notice to it), the minimap's
//! (drawn over the game's own, from where we and our party are: map.rs) and the damage ranking's.
use crate::notify::{Channel, Device, Notice, Sink};
use crate::{App, save_config};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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
}

impl Widget {
    const ALL: [Widget; 3] = [Widget::Notice, Widget::Minimap, Widget::Meter];

    fn index(self) -> usize {
        self as usize
    }

    fn label(self) -> &'static str {
        match self {
            Widget::Notice => "ov-notice",
            Widget::Minimap => "ov-minimap",
            Widget::Meter => "ov-meter",
        }
    }

    fn page(self) -> &'static str {
        match self {
            Widget::Notice => "index.html#/overlay/notice",
            Widget::Minimap => "index.html#/overlay/minimap",
            Widget::Meter => "index.html#/overlay/meter",
        }
    }

    /// Its size before the page says what it needs (logical pixels, at the scale of 100).
    fn start_size(self) -> (f64, f64) {
        match self {
            Widget::Notice => (340.0, 120.0),
            Widget::Minimap => (200.0, 232.0),
            Widget::Meter => (260.0, 200.0),
        }
    }
}

/// Where a floating window is and how it is held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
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
#[serde(rename_all = "camelCase", default)]
pub struct OverlayConfig {
    pub notice: OverlayFrame,
    /// Seconds a notice stays (0: until closed).
    pub notice_secs: u32,
    pub minimap: MinimapConfig,
    pub meter: MeterConfig,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            notice: OverlayFrame::default(),
            notice_secs: 8,
            minimap: MinimapConfig::default(),
            meter: MeterConfig::default(),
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
        self
    }

    fn frame(&self, w: Widget) -> &OverlayFrame {
        match w {
            Widget::Notice => &self.notice,
            Widget::Minimap => &self.minimap.frame,
            Widget::Meter => &self.meter.frame,
        }
    }

    fn frame_mut(&mut self, w: Widget) -> &mut OverlayFrame {
        match w {
            Widget::Notice => &mut self.notice,
            Widget::Minimap => &mut self.minimap.frame,
            Widget::Meter => &mut self.meter.frame,
        }
    }
}

/// The damage ranking of the fight going on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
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
#[serde(rename_all = "camelCase", default)]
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
    /// The zoom it has now (f64 bits; 0: none yet), with the game's size in it.
    zoom: AtomicU64,
    /// What its page asked for (css pixels), to size it again when the zoom changes.
    fit: Mutex<(f64, f64)>,
}

/// What the windows hold in the running app.
#[derive(Default)]
pub struct Overlay {
    slots: [Slot; 3],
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

/// Keep the pinned windows on the game window: where they were put in it, and as big as it has grown.
fn follow(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let mut game = None;
            let mut looked = false;
            for w in Widget::ALL {
                let Some(win) = app.get_webview_window(w.label()) else {
                    continue;
                };
                let f = frame(&app, w);
                if !f.pinned || f.rel_x.is_none() {
                    continue;
                }
                if !looked {
                    game = crate::gamewin::client();
                    looked = true;
                }
                if game.is_none() {
                    continue;
                }
                zoom(&app, w, &win, zoom_for(&f, game));
                if let Some(t) = target_for(&f, game)
                    && win.outer_position().is_ok_and(|p| p != t)
                {
                    let _ = win.set_position(t);
                }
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
    let size = w.start_size();
    let m = app.primary_monitor().ok()??;
    let f = m.scale_factor();
    let (pw, ph) = ((size.0 * scale * f) as i32, (size.1 * scale * f) as i32);
    let (mw, mh) = (m.size().width as i32, m.size().height as i32);
    let margin = (MARGIN * f) as i32;
    let (x, y) = match w {
        Widget::Notice => (
            m.position().x + mw - pw - margin,
            m.position().y + mh - ph - margin * 2,
        ),
        Widget::Minimap => (
            m.position().x + mw - pw - margin,
            m.position().y + margin * 2,
        ),
        Widget::Meter => (m.position().x + margin, m.position().y + margin * 2),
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
    let size = w.start_size();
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
    let win = WebviewWindowBuilder::new(app, w.label(), WebviewUrl::App(w.page().into()))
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
pub fn show(app: &AppHandle, shown: String) {
    let w = Widget::Notice;
    let slot = app.state::<Overlay>();
    let slot = slot.of(w);
    if app.get_webview_window(w.label()).is_some() && slot.ready.load(Ordering::SeqCst) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&shown) {
            let _ = app.emit_to(w.label(), "notify", v);
        }
        return;
    }
    slot.pending.lock().push(shown);
    open(app, w);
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
    pub dps: f64,
    /// Of what the rows listed made.
    pub share: f64,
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

/// The best `rows` of a fight, pets left out unless shown, shares of what is left.
pub fn ranking(v: &mmk_meter::view::MeterView, rows: usize, pets: bool, own: &[String]) -> Ranking {
    use mmk_meter::view::Role;
    let mut all: Vec<&mmk_meter::view::ActorView> = v
        .actors
        .iter()
        .filter(|a| pets || a.kind != Role::Pet)
        .collect();
    all.sort_by(|a, b| b.total.cmp(&a.total));
    let sum = all.iter().map(|a| a.total).sum::<u64>().max(1);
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
                dps: a.dps,
                share: a.total as f64 / sum as f64,
                mine: a.kind == Role::Me || a.name.as_ref().is_some_and(|n| own.contains(n)),
                pet: a.kind == Role::Pet,
            })
            .collect(),
    }
}

/// The fight going on, to the ranking window if it is on: at most a few times a second.
pub fn meter(app: &AppHandle, v: &mmk_meter::view::MeterView) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let (on, rows, pets, own) = {
        let st = app.state::<App>();
        let c = st.config.lock();
        let p = c.prefs.clone().unwrap_or_default();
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
    let mut last = LAST.lock();
    if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(200)) {
        return;
    }
    *last = Some(std::time::Instant::now());
    drop(last);
    feed(app, Widget::Meter, "ranking", &ranking(v, rows, pets, &own));
}

/// Notices for the window, by `Channel::Overlay`; none in quiet hours.
pub struct Notices(pub AppHandle);

impl Sink for Notices {
    fn deliver(&self, n: &Notice, _devices: &HashMap<String, Device>) {
        if n.quiet || !n.channels.contains(&Channel::Overlay) {
            return;
        }
        let Ok(json) = serde_json::to_string(n) else {
            return;
        };
        show(&self.0, crate::notice_for(&self.0, None, &json));
    }
}

/// The windows the settings ask for are there, the others are not; the scale is taken. At start, and as the settings
/// change.
pub fn apply(app: &AppHandle) {
    static FOLLOWING: std::sync::Once = std::sync::Once::new();
    FOLLOWING.call_once(|| follow(app.clone()));
    for w in Widget::ALL {
        let open_now = app.get_webview_window(w.label());
        let wanted = match w {
            Widget::Notice => open_now.is_some(),
            Widget::Minimap => app.state::<App>().config.lock().overlay.minimap.on,
            Widget::Meter => app.state::<App>().config.lock().overlay.meter.on,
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
        let off = match widget {
            Widget::Notice => false,
            Widget::Minimap => !c.overlay.minimap.on,
            Widget::Meter => !c.overlay.meter.on,
        };
        if off {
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
                f.rel_x = Some(f64::from(p.x - g.x) / f64::from(g.w));
                f.rel_y = Some(f64::from(p.y - g.y) / f64::from(g.h));
                f.ref_h = Some(g.h as u32);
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
}
