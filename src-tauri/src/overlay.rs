//! Floating windows over the game. Each is a window of its own (transparent, no frame, above other windows, not in the
//! taskbar) showing a page of the UI (`#/overlay/<name>`, src/overlay/).
//!
//! A window is either being placed (`OverlayFrame::pinned` false: a handle to drag it by, a button to pin it, it takes the
//! mouse) or pinned (no handle, the mouse goes through it to the game). A pinned window is open only while it has
//! something to show.
//!
//! The first window is the notices' (`Channel::Overlay`): the `Sink` here hands each notice to it.
use crate::notify::{Channel, Device, Notice, Sink};
use crate::{App, save_config};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

/// The notices' window.
pub const NOTICE: &str = "ov-notice";
/// Where it is first: this far (logical pixels) from the corner of the screen.
const MARGIN: f64 = 24.0;
/// Its size before the page says what it needs (logical pixels, at the scale of 100).
const START_SIZE: (f64, f64) = (340.0, 120.0);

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
}

impl Default for OverlayFrame {
    fn default() -> Self {
        Self {
            pinned: false,
            x: None,
            y: None,
            scale: 100,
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
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            notice: OverlayFrame::default(),
            notice_secs: 8,
        }
    }
}

impl OverlayConfig {
    pub fn clamped(mut self) -> Self {
        self.notice = self.notice.clamped();
        self.notice_secs = self.notice_secs.min(300);
        self
    }
}

/// What the windows hold in the running app.
#[derive(Default)]
pub struct Overlay {
    /// The notices' page is listening (it asked for what came before: `overlay_take`).
    ready: AtomicBool,
    /// Notices (as the page takes them) that came while it was not.
    pending: Mutex<Vec<String>>,
    /// The latest move of the window; only its own save goes through.
    moved: AtomicU64,
    /// Opening, in another thread now.
    opening: AtomicBool,
}

fn frame(app: &AppHandle) -> OverlayFrame {
    app.state::<App>().config.lock().overlay.notice.clone()
}

fn save(app: &AppHandle) {
    let st = app.state::<App>();
    if let Err(e) = save_config(&st) {
        crate::log::warn(format_args!("overlay: could not save the settings: {e}"));
    }
}

/// Where the window goes when it has no place yet: the bottom right of the main screen.
fn start_position(app: &AppHandle, size: (f64, f64), scale: f64) -> Option<PhysicalPosition<i32>> {
    let m = app.primary_monitor().ok()??;
    let f = m.scale_factor();
    let (w, h) = ((size.0 * scale * f) as i32, (size.1 * scale * f) as i32);
    let (mw, mh) = (m.size().width as i32, m.size().height as i32);
    let margin = (MARGIN * f) as i32;
    Some(PhysicalPosition::new(
        m.position().x + mw - w - margin,
        m.position().y + mh - h - margin * 2,
    ))
}

/// Make the notices' window, in another thread (a window made inside a command of the window's own can hang).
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
    if app.get_webview_window(NOTICE).is_some() {
        return Ok(());
    }
    let st = app.state::<Overlay>();
    st.ready.store(false, Ordering::SeqCst);
    let f = frame(app);
    let scale = f64::from(f.scale) / 100.0;
    let gpu = app.state::<App>().gpu;
    // The same arguments as the main window's: windows of one app must be made alike.
    let base = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == crate::web::MAIN_WINDOW)
        .and_then(|w| w.additional_browser_args.clone())
        .unwrap_or_default();
    let w = WebviewWindowBuilder::new(
        app,
        NOTICE,
        WebviewUrl::App("index.html#/overlay/notice".into()),
    )
    .title("MMK")
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .focused(false)
    .inner_size(START_SIZE.0 * scale, START_SIZE.1 * scale)
    .additional_browser_args(&crate::browser_args(&base, gpu))
    .build()?;
    let _ = w.set_zoom(scale);
    let at = match (f.x, f.y) {
        (Some(x), Some(y)) => Some(PhysicalPosition::new(x, y)),
        _ => start_position(app, START_SIZE, scale),
    };
    if let Some(p) = at {
        let _ = w.set_position(p);
    }
    let _ = w.set_ignore_cursor_events(f.pinned);
    let handle = app.clone();
    w.on_window_event(move |e| match e {
        WindowEvent::Moved(p) => moved(&handle, p.x, p.y),
        WindowEvent::Destroyed => {
            let st = handle.state::<Overlay>();
            st.ready.store(false, Ordering::SeqCst);
            // A notice came as the window went: it needs a new one.
            if !st.pending.lock().is_empty() {
                open(&handle);
            }
        }
        _ => {}
    });
    Ok(())
}

/// The window was moved (by hand, while it is not pinned): remember where, once it stops.
fn moved(app: &AppHandle, x: i32, y: i32) {
    {
        let st = app.state::<App>();
        let mut c = st.config.lock();
        if c.overlay.notice.pinned {
            return;
        }
        c.overlay.notice.x = Some(x);
        c.overlay.notice.y = Some(y);
    }
    let n = app.state::<Overlay>().moved.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if app.state::<Overlay>().moved.load(Ordering::SeqCst) == n {
            save(&app);
        }
    });
}

/// A notice (`shown`: as the page takes it) goes to the window, making it first if it is not there.
pub fn show(app: &AppHandle, shown: String) {
    let st = app.state::<Overlay>();
    if app.get_webview_window(NOTICE).is_some() && st.ready.load(Ordering::SeqCst) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&shown) {
            let _ = app.emit_to(NOTICE, "notify", v);
        }
        return;
    }
    st.pending.lock().push(shown);
    open(app);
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

/// The settings changed: the window takes the scale.
pub fn apply(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(NOTICE) {
        let _ = w.set_zoom(f64::from(frame(app).scale) / 100.0);
        let _ = app.emit_to(NOTICE, "overlay", ());
    }
}

/// The page is up and listening: what came before it was, and later notices come as events.
#[tauri::command]
pub fn overlay_take(app: AppHandle) -> Vec<String> {
    let st = app.state::<Overlay>();
    let mut p = st.pending.lock();
    st.ready.store(true, Ordering::SeqCst);
    std::mem::take(&mut *p)
}

/// Open the window to place it: not pinned, with its handle.
#[tauri::command]
pub fn overlay_edit(app: AppHandle) {
    app.state::<App>().config.lock().overlay.notice.pinned = false;
    save(&app);
    if let Some(w) = app.get_webview_window(NOTICE) {
        let _ = w.set_ignore_cursor_events(false);
        let _ = w.show();
        let _ = app.emit_to(NOTICE, "overlay", ());
    } else {
        open(&app);
    }
}

/// Pin the window where it is (`pinned`), or let it be moved again.
#[tauri::command]
pub fn overlay_pin(app: AppHandle, pinned: bool) {
    app.state::<App>().config.lock().overlay.notice.pinned = pinned;
    save(&app);
    if let Some(w) = app.get_webview_window(NOTICE) {
        let _ = w.set_ignore_cursor_events(pinned);
        let _ = app.emit_to(NOTICE, "overlay", ());
    }
}

/// The window's page needs this much room (css pixels, before the scale).
#[tauri::command]
pub fn overlay_fit(app: AppHandle, width: f64, height: f64) {
    if let Some(w) = app.get_webview_window(NOTICE) {
        let s = f64::from(frame(&app).scale) / 100.0;
        let (width, height) = (width.clamp(40.0, 1200.0), height.clamp(20.0, 1600.0));
        let _ = w.set_size(tauri::LogicalSize::new(width * s, height * s));
    }
}

/// A pinned window with nothing to show goes (it comes back with the next notice).
#[tauri::command]
pub fn overlay_idle(app: AppHandle) {
    if frame(&app).pinned
        && let Some(w) = app.get_webview_window(NOTICE)
    {
        app.state::<Overlay>().ready.store(false, Ordering::SeqCst);
        let _ = w.destroy();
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
