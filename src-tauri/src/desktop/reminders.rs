use super::{
    Availability, Runtime, native_locale,
    notification::{self, Channel, Outcome},
    visible,
};
use crate::meter::{
    field_recording::{Desktop, FieldRecording, Locale},
    query::CombatReader,
    work::Ticket,
};
use std::{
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
    use crate::sidecar::commands::LaunchMode;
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
    let reminder = dispatch(
        reader,
        prefs,
        minute(),
        now_ms,
        |(channel, ticket)| match channel {
            Channel::Mobile => crate::remote::push::submit(app, Some(ticket.clone())),
            Channel::App if visible(app, "main") => Outcome::Submitted,
            Channel::Windows => {
                notification::toast(&app.config().identifier, native_locale(locale), true)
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
    mut submit: impl FnMut((Channel, &Ticket)) -> Outcome,
) -> Option<Reminder> {
    let ticket = reader.work(|w| w.take_due(now()))?;
    let report = notification::deliver(prefs, minute, |channel| {
        if reader
            .work(|w| Some(w.valid(&ticket, now())))
            .unwrap_or(false)
        {
            submit((channel, &ticket))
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
) -> bool {
    let mut active = runtime.reminders.lock().unwrap();
    if active.is_empty() {
        return false;
    }
    if notification::quiet(prefs, minute()) {
        active.clear();
        return false;
    }
    let ms = now_ms();
    let now = Instant::now();
    reader
        .work(|w| {
            active.retain(|r| r.until > now && w.valid(&r.ticket, ms));
            Some(active.iter().any(|r| {
                if overlay {
                    r.on_overlay && prefs.on_overlay
                } else {
                    r.in_app && prefs.in_app
                }
            }))
        })
        .unwrap_or(false)
}

pub(super) fn seconds(reader: &CombatReader) -> Option<i64> {
    reader.work(|w| w.seconds(now_ms()))
}

#[tauri::command]
pub fn work_notice(
    app: AppHandle,
    reader: State<'_, Arc<CombatReader>>,
    runtime: State<'_, Runtime>,
    settings: State<'_, Arc<FieldRecording>>,
) -> bool {
    current(&reader, &runtime, settings.desktop().0, false) && visible(&app, "main")
}
