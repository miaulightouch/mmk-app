use super::{
    Availability, Runtime, native_locale,
    notification::{self, Channel, Outcome},
    visible,
};
use crate::meter::work::restock::{Intent, TIMEOUT};
use crate::meter::{
    field_recording::{Desktop, FieldRecording, Locale},
    query::CombatReader,
    work::{Notice, Ticket, Work},
};
use crate::sidecar::commands::{LaunchMode, SupervisorSlot};
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager, State};

pub(crate) struct Reminder {
    ticket: Ticket,
    until: Instant,
    in_app: bool,
    on_overlay: bool,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn minute() -> u16 {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    now.wHour * 60 + now.wMinute
}

pub(crate) fn mobile_allowed(app: &AppHandle, ticket: Option<&Ticket>) -> bool {
    let prefs = app.state::<Arc<FieldRecording>>().desktop().0;
    let reader = app.state::<Arc<CombatReader>>();
    prefs.mobile
        && !notification::quiet(prefs, minute())
        && *app.state::<LaunchMode>() == LaunchMode::Live
        && reader.desktop_live()
        && ticket.is_none_or(|t| reader.work(|w| Some(w.valid(t, now_ms()))).unwrap_or(false))
}

pub(super) fn tick(
    app: &AppHandle,
    reader: &CombatReader,
    runtime: &Runtime,
    prefs: Desktop,
    locale: Option<Locale>,
    overlay: Availability,
) {
    if let Some(probe) = reader.work(|w| w.restock_query(now_ms())) {
        let current = app.state::<Arc<CombatReader>>().inner().clone();
        let supervisor = app.state::<SupervisorSlot>().lock().unwrap().clone();
        tauri::async_runtime::spawn_blocking(move || {
            use mmk_proto::v1::response::Body;
            let reply = supervisor.and_then(|s| s.request(probe.request(), TIMEOUT).ok());
            let catalog = match &reply {
                Some(Body::Content(reply)) => Some(reply),
                _ => None,
            };
            current.work(|w| Some(w.restock_complete(probe, catalog, now_ms())));
        });
    }
    let reminder = dispatch(
        reader,
        prefs,
        minute(),
        now_ms,
        |(channel, ticket, notices)| match channel {
            Channel::Mobile => crate::remote::push::submit(app, Some(ticket.clone())),
            Channel::App if visible(app, "main") => Outcome::Submitted,
            Channel::Windows => {
                notification::toast(&app.config().identifier, native_locale(locale), notices)
                    .unwrap_or(Outcome::Failed)
            }
            Channel::Overlay
                if prefs.overlay
                    && matches!(overlay, Availability::Ready | Availability::Waiting) =>
            {
                Outcome::Submitted
            }
            _ => Outcome::Unavailable,
        },
    );
    let mut active = runtime.reminders.lock().unwrap();
    active.retain(|r| r.until > Instant::now());
    if let Some(reminder) = reminder {
        active.push(reminder);
    }
}

pub(crate) fn dispatch(
    reader: &CombatReader,
    prefs: Desktop,
    minute: u16,
    now: impl Fn() -> i64,
    mut submit: impl FnMut((Channel, &Ticket, &BTreeSet<Notice>)) -> Outcome,
) -> Option<Reminder> {
    let ticket = reader.work(|w| w.take_due(now()))?;
    let report = notification::deliver(prefs, minute, |channel| {
        let notices = reader
            .work(|w| Some(w.notices(&ticket, now())))
            .unwrap_or_default();
        if !notices.is_empty() {
            submit((channel, &ticket, &notices))
        } else {
            Outcome::Unavailable
        }
    });
    if report.in_app == Outcome::Submitted || report.on_overlay == Outcome::Submitted {
        Some(Reminder {
            ticket,
            until: Instant::now() + Duration::from_secs(10),
            in_app: report.in_app == Outcome::Submitted,
            on_overlay: report.on_overlay == Outcome::Submitted,
        })
    } else {
        None
    }
}

pub(super) fn current(
    reader: &CombatReader,
    runtime: &Runtime,
    prefs: Desktop,
    overlay: bool,
) -> BTreeSet<Notice> {
    let mut active = runtime.reminders.lock().unwrap();
    if active.is_empty() {
        return BTreeSet::new();
    }
    if notification::quiet(prefs, minute()) {
        active.clear();
        return BTreeSet::new();
    }
    let ms = now_ms();
    let now = Instant::now();
    reader
        .work(|w| {
            let mut current = BTreeSet::new();
            active.retain(|r| {
                if r.until <= now {
                    return false;
                }
                let valid = w.notices(&r.ticket, ms);
                if valid.is_empty() {
                    return false;
                }
                if (overlay && r.on_overlay && prefs.on_overlay)
                    || (!overlay && r.in_app && prefs.in_app)
                {
                    current.extend(valid);
                }
                true
            });
            Some(current)
        })
        .unwrap_or_default()
}

pub(super) fn seconds(reader: &CombatReader) -> Option<i64> {
    reader.work(|w| w.seconds(now_ms()))
}

// desktop::restrict admits only the main webview. No remote command invokes these.
#[tauri::command]
pub(crate) fn restock_apply(
    mode: State<'_, LaunchMode>,
    reader: State<'_, Arc<CombatReader>>,
    intent: Intent,
) -> bool {
    *mode == LaunchMode::Live
        && reader.desktop_live()
        && reader
            .work(|w| Some(w.restock_apply(intent)))
            .unwrap_or(false)
}

#[derive(Default, serde::Serialize)]
pub(crate) struct RestockStatus {
    enabled: bool,
    policy: u64,
    until: Option<i64>,
}

// Re-read the actual submitted App ticket after the asynchronous notice pull.
// Bound display by both the native retention period and the scheduled instant.
pub(crate) fn restock_until(
    w: &mut Work,
    active: &[Reminder],
    prefs: Desktop,
    minute: u16,
    now: i64,
) -> Option<i64> {
    if !prefs.in_app || notification::quiet(prefs, minute) {
        return None;
    }
    active
        .iter()
        .filter_map(|r| {
            if !r.in_app || !w.notices(&r.ticket, now).contains(&Notice::Restock) {
                return None;
            }
            let remaining = r.until.checked_duration_since(Instant::now())?.as_millis() as i64;
            Some(r.ticket.restock_deadline()?.min(now + remaining))
        })
        .max()
}

#[tauri::command]
pub(crate) fn restock_check(
    app: AppHandle,
    reader: State<'_, Arc<CombatReader>>,
    runtime: State<'_, Runtime>,
    settings: State<'_, Arc<FieldRecording>>,
    page: u64,
    subscription: u64,
    sequence: u64,
) -> RestockStatus {
    let visible = visible(&app, "main");
    let active = runtime.reminders.lock().unwrap();
    let prefs = settings.desktop().0;
    reader
        .work(|w| {
            if !w.connected(page, subscription) {
                return None;
            }
            let enabled = w.restock_check(page, subscription, sequence);
            Some(RestockStatus {
                enabled,
                policy: w.policy(),
                until: if enabled && visible {
                    restock_until(w, &active, prefs, minute(), now_ms())
                } else {
                    None
                },
            })
        })
        .unwrap_or_default()
}

#[tauri::command]
pub fn active_reminders(
    app: AppHandle,
    reader: State<'_, Arc<CombatReader>>,
    runtime: State<'_, Runtime>,
    settings: State<'_, Arc<FieldRecording>>,
) -> BTreeSet<Notice> {
    if visible(&app, "main") {
        current(&reader, &runtime, settings.desktop().0, false)
    } else {
        BTreeSet::new()
    }
}
