mod instance;
pub(crate) mod notification;
pub(crate) mod reminders;
mod overlay;
mod tray;

use crate::{
    meter::{
        field_recording::{FieldRecording, Locale},
        query::{CombatReader, Damage},
    },
    sidecar::commands::LaunchMode,
};
use notification::{Channel, Outcome, deliver};
use serde::Serialize;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, State};

// Tauri custom commands otherwise accept calls from every webview.
pub fn restrict(
    handler: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool,
) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool {
    move |invoke| {
        let allowed = match invoke.message.webview_ref().label() {
            "main" => invoke.message.command() != "overlay_snapshot",
            overlay::LABEL => invoke.message.command() == "overlay_snapshot",
            _ => false,
        };
        allowed && handler(invoke)
    }
}

#[derive(Default)]
struct Gate {
    reader: Option<Arc<CombatReader>>,
    closing: bool,
    writes: usize,
    exited: bool,
}

#[derive(Default, Clone)]
pub struct Lifecycle(Arc<Mutex<Gate>>);

pub struct Write(Lifecycle);
impl Drop for Write {
    fn drop(&mut self) {
        let life = &self.0;
        life.0.lock().unwrap().writes -= 1;
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    Hide,
    Exit,
    Ignore,
}

impl Lifecycle {
    pub(crate) fn new(reader: Arc<CombatReader>) -> Self {
        Self(Arc::new(Mutex::new(Gate {
            reader: Some(reader),
            ..Default::default()
        })))
    }
    pub fn begin(&self) -> Option<Write> {
        let mut gate = self.0.lock().unwrap();
        if gate.closing {
            return None;
        }
        gate.writes += 1;
        Some(Write(self.clone()))
    }

    pub(crate) fn quit(&self) {
        self.close(false, false);
    }

    fn close(&self, resident: bool, icon: bool) -> Action {
        let mut gate = self.0.lock().unwrap();
        if gate.closing {
            return Action::Ignore;
        }
        if resident && icon {
            return Action::Hide;
        }
        gate.closing = true;
        if let Some(reader) = &gate.reader {
            reader.work(|w| Some(w.restock_exit()));
        }
        Action::Exit
    }

    fn exit_ready(&self) -> bool {
        let mut gate = self.0.lock().unwrap();
        if !gate.closing || gate.writes != 0 || gate.exited {
            return false;
        }
        gate.exited = true;
        true
    }
}

#[derive(Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Availability {
    #[default]
    Off,
    Ready,
    Failed,
    Waiting,
    Paused,
}

#[derive(Clone, Copy, Default, Serialize)]
pub struct Status {
    tray: Availability,
    overlay: Availability,
}

#[derive(Default)]
pub struct Runtime {
    status: Mutex<Status>,
    paused: AtomicBool,
    notice: Mutex<Option<Instant>>,
    reminders: Mutex<Vec<reminders::Reminder>>,
}

#[cfg(debug_assertions)]
#[tauri::command]
pub fn recording_close(
    window: tauri::WebviewWindow,
    mode: State<'_, LaunchMode>,
) -> Result<(), ()> {
    if *mode != LaunchMode::Recording || window.label() != "main" {
        return Err(());
    }
    window.close().map_err(|_| ())
}

#[tauri::command]
pub fn desktop_status(runtime: State<'_, Runtime>) -> Status {
    *runtime.status.lock().unwrap()
}

fn visible(app: &AppHandle, label: &str) -> bool {
    app.get_webview_window(label)
        .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true))
}

pub(crate) fn native_locale(locale: Option<Locale>) -> Locale {
    locale.unwrap_or_else(|| {
        let mut name = [0u16; 85];
        unsafe {
            windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name);
        }
        match String::from_utf16_lossy(&name[..2]).as_str() {
            "en" => Locale::English,
            "ja" => Locale::Japanese,
            _ => Locale::TraditionalChinese,
        }
    })
}

#[tauri::command]
pub fn desktop_test(
    reader: State<'_, Arc<CombatReader>>,
    app: AppHandle,
    settings: State<'_, Arc<FieldRecording>>,
    runtime: State<'_, Runtime>,
    mode: State<'_, LaunchMode>,
) -> notification::Report {
    let (prefs, locale) = settings.desktop();
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    deliver(
        prefs,
        now.wHour * 60 + now.wMinute,
        |channel| match channel {
            _ if *mode != LaunchMode::Live || !reader.desktop_live() => Outcome::Unavailable,
            Channel::Mobile => crate::remote::push::submit(&app, None),
            Channel::App if visible(&app, "main") => Outcome::Submitted,
            Channel::Windows if *mode == LaunchMode::Live => {
                notification::toast(&app.config().identifier, native_locale(locale), &Default::default())
                    .unwrap_or(Outcome::Failed)
            }
            Channel::Overlay
                if prefs.overlay
                    && matches!(runtime.status.lock().unwrap().overlay, Availability::Ready | Availability::Waiting) =>
            {
                *runtime.notice.lock().unwrap() = Some(Instant::now() + Duration::from_secs(10));
                Outcome::Submitted
            }
            _ => Outcome::Unavailable,
        },
    )
}

#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct Snapshot {
    work_seconds: Option<i64>,
    reminders: std::collections::BTreeSet<crate::meter::work::Notice>,
    damage: Option<Damage>,
    minimap: Option<crate::meter::minimap::Snapshot>,
    notice: bool,
    locale: Locale,
}

#[tauri::command]
pub async fn overlay_snapshot(
    app: AppHandle,
    reader: State<'_, Arc<CombatReader>>,
    runtime: State<'_, Runtime>,
    settings: State<'_, Arc<FieldRecording>>,
) -> Result<Option<Snapshot>, ()> {
    let active = || {
        runtime.status.lock().unwrap().overlay == Availability::Ready
            && !runtime.paused.load(Ordering::Relaxed)
    };
    let Some(key) = reader.desktop_source().filter(|_| active()) else {
        return Ok(None);
    };
    let source = Arc::clone(&reader);
    let damage = match tauri::async_runtime::spawn_blocking(move || source.live_damage())
        .await
        .map_err(|_| ())?
    {
        Ok(damage) => damage,
        Err(crate::meter::query::ReadError::Stale) => None,
        Err(_) => return Err(()),
    };
    let (prefs, locale) = settings.desktop();
    if !prefs.overlay || !active() || !visible(&app, overlay::LABEL) {
        return Ok(None);
    }
    let notice = runtime
        .notice
        .lock()
        .unwrap()
        .is_some_and(|until| until > Instant::now());
    let work_seconds = reminders::seconds(&reader);
    let reminders = reminders::current(&reader, &runtime, prefs, true);
    let Ok((damage, minimap)) = reader.finish_overlay(key, damage, prefs.minimap) else {
        return Ok(None);
    };
    Ok(Some(Snapshot {
        work_seconds,
        reminders,
        damage,
        minimap,
        notice,
        locale: native_locale(locale),
    }))
}

pub fn enter(mode: LaunchMode, product: &str) -> windows::core::Result<Option<instance::Instance>> {
    let quit = std::env::args_os().skip(1).any(|arg| arg == "--quit");
    let tag = if mode == LaunchMode::Live {
        product.to_owned()
    } else {
        let id = std::env::var("MMK_HISTORY_TEST_ID")
            .ok()
            .filter(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .unwrap_or_else(|| std::process::id().to_string());
        format!("{product}-test-{mode:?}-{id}")
    };
    instance::enter(&tag, quit)
}

fn restore(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

fn quit(app: &AppHandle) {
    app.state::<Lifecycle>().quit();
}

pub fn close(app: &AppHandle) {
    let resident = app.state::<Arc<FieldRecording>>().desktop().0.tray;
    let life = app.state::<Lifecycle>();
    if life.close(resident, resident && tray::healthy(app)) == Action::Hide
        && let Some(main) = app.get_webview_window("main")
        && main.hide().is_err()
    {
        restore(app);
    }
}

pub fn start(app: AppHandle, instance: instance::Instance, live: bool) -> std::io::Result<()> {
    app.manage(Runtime::default());
    app.manage(Lifecycle::new(
        app.state::<Arc<CombatReader>>().inner().clone(),
    ));
    app.manage(instance);
    tray::register(&app);
    std::thread::Builder::new()
        .name("desktop".into())
        .spawn(move || {
            let runtime = app.state::<Runtime>();
            let life = app.state::<Lifecycle>();
            let settings = app.state::<Arc<FieldRecording>>();
            let instance = app.state::<instance::Instance>();
            let mut tray = tray::Icon::default();
            let reader = app.state::<Arc<CombatReader>>();
            loop {
                if instance.quit() {
                    quit(&app)
                }
                if life.exit_ready() {
                    app.exit(0);
                    break;
                }
                if let Some(on)=instance.remote(){crate::remote::toggle(&app,on);}
                if instance.restore() {
                    restore(&app)
                }
                let (prefs, locale) = settings.desktop();
                if !prefs.tray || !prefs.overlay {
                    runtime.paused.store(false, Ordering::Relaxed);
                }
                let paused = runtime.paused.load(Ordering::Relaxed);
                let can_show = live && reader.desktop_live();
                let icon = tray.update(&app, prefs.tray, native_locale(locale), paused);
                let overlay = if !prefs.overlay || paused {
                    overlay::hide(&app);
                    if prefs.overlay {
                        Availability::Paused
                    } else {
                        Availability::Off
                    }
                } else if !can_show {
                    overlay::hide(&app);
                    Availability::Waiting
                } else {
                    match overlay::sync(&app, prefs.corner, live, prefs.minimap) {
                        Ok(true) => Availability::Ready,
                        Ok(false) => Availability::Waiting,
                        Err(()) => {
                            overlay::hide(&app);
                            Availability::Failed
                        }
                    }
                };
                if !can_show || !matches!(overlay, Availability::Ready | Availability::Waiting) {
                    *runtime.notice.lock().unwrap() = None
                }
                *runtime.status.lock().unwrap() = Status {
                    tray: icon,
                    overlay,
                };
                if can_show {
                    reminders::tick(&app, &reader, &runtime, prefs, locale, overlay);
                } else {
                    runtime.reminders.lock().unwrap().clear();
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        })?;
    Ok(())
}
#[cfg(test)]
mod desktop_contract {
    use super::*;
    use crate::meter::field_recording::Desktop;
    #[test]
    fn quiet_intervals_and_channels_are_independent() {
        let mut prefs = Desktop {
            quiet: true,
            in_app: true,
            windows: true,
            on_overlay: true,
            mobile: true,
            ..Desktop::default()
        };
        for minute in [1320, 1439, 0, 419] {
            let result = deliver(prefs, minute, |_| panic!("quiet"));
            assert_eq!(result.windows, Outcome::Suppressed);
            assert_eq!(result.mobile, Outcome::Suppressed);
        }
        for minute in [420, 1319] {
            let result = deliver(prefs, minute, |channel| match channel {
                Channel::App => Outcome::Submitted,
                Channel::Windows => Outcome::Failed,
                Channel::Overlay | Channel::Mobile => Outcome::Unavailable,
            });
            assert_eq!(result.in_app, Outcome::Submitted);
            assert_eq!(result.windows, Outcome::Failed);
            assert_eq!(result.on_overlay, Outcome::Unavailable);
        }
        prefs.start = 420;
        prefs.end = 1320;
        assert_eq!(
            deliver(prefs, 420, |_| panic!("quiet")).in_app,
            Outcome::Suppressed
        );
        prefs.in_app = false;
        prefs.quiet = false;
        assert_eq!(
            deliver(prefs, 420, |_| Outcome::Submitted).in_app,
            Outcome::Off
        );
    }

    #[test]
    fn close_requires_a_usable_tray_and_exit_is_idempotent() {
        let life = Lifecycle::default();
        let write = life.begin().unwrap();
        assert!(!life.exit_ready());
        assert_eq!(life.close(true, true), Action::Hide);
        assert_eq!(life.close(true, false), Action::Exit);
        assert_eq!(life.close(true, true), Action::Ignore);
        assert!(life.begin().is_none());
        assert!(!life.exit_ready());
        drop(write);
        assert!(life.exit_ready());
        assert!(!life.exit_ready());
        assert_eq!(Lifecycle::default().close(false, true), Action::Exit);
    }

    #[test]
    fn restock_exit_invalidates_subscription_before_settings_write_finishes() {
        let reader = Arc::new(CombatReader::new(Arc::new(Mutex::new(
            crate::meter::Meter::default(),
        ))));
        let life = Lifecycle::new(reader.clone());
        reader.work(|w| {
            let page = w.restock_page();
            assert!(w.restock_bind(page, 1));
            Some(())
        });
        let _write = life.begin().unwrap();
        assert_eq!(life.close(true, true), Action::Hide);
        assert_eq!(reader.work(|w| Some(w.connected(1, 1))), Some(true));
        assert_eq!(life.close(false, false), Action::Exit);
        assert!(!life.exit_ready());
        assert_eq!(reader.work(|w| Some(w.connected(1, 1))), Some(false));
        assert_eq!(reader.work(|w| Some(w.restock_bind(1, 2))), Some(false));
    }

    #[test]
    fn single_instance_events_are_isolated() {
        let id = format!("mmk-unit-{}", std::process::id());
        assert!(instance::enter(&id, true).unwrap().is_none());
        let one = instance::enter(&id, false).unwrap().unwrap();
        let two = instance::enter(&format!("{id}-other"), false)
            .unwrap()
            .unwrap();
        assert!(instance::enter(&id, false).unwrap().is_none());
        assert!(one.restore());
        assert!(instance::enter(&id, true).unwrap().is_none());
        assert!(one.quit());
        assert!(!two.quit() && !two.restore());
    }
    #[test]
    fn geometry_stays_inside_the_game_on_a_negative_monitor() {
        use crate::meter::field_recording::Corner::*;
        let rect = [-1200, -200, -100, 700];
        assert_eq!(overlay::position(rect, 144, BottomRight, true), Some([-640, 100, 540, 600]));
        assert_eq!(overlay::position([0,0,400,280], 96, TopLeft, true), Some([0,0,360,240]));
        assert_eq!(
            overlay::position(rect, 96, TopLeft, false),
            Some([-1200, -200, 360, 240])
        );
        assert_eq!(
            overlay::position(rect, 144, BottomRight, false),
            Some([-640, 340, 540, 360])
        );
        assert_eq!(
            overlay::position(rect, 96, BottomLeft, false),
            Some([-1200, 460, 360, 240])
        );
        assert_eq!(
            overlay::position(rect, 96, TopRight, false),
            Some([-460, -200, 360, 240])
        );
        assert_eq!(overlay::position([0, 0, 100, 100], 96, TopRight, false), None);
    }
}
