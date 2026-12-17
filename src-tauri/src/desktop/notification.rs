use crate::meter::field_recording::{Desktop, Locale};
use serde::Serialize;
use windows::{Data::Xml::Dom::XmlDocument, UI::Notifications::*, core::HSTRING};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Off,
    Suppressed,
    Unavailable,
    Failed,
    Submitted,
}

pub enum Channel {
    App,
    Windows,
    Overlay,
    Mobile,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub in_app: Outcome,
    pub windows: Outcome,
    pub on_overlay: Outcome,
    pub mobile: Outcome,
}

pub(super) fn quiet(p: Desktop, now: u16) -> bool {
    p.quiet
        && if p.start < p.end {
            (p.start..p.end).contains(&now)
        } else {
            now >= p.start || now < p.end
        }
}

pub fn deliver(p: Desktop, now: u16, mut submit: impl FnMut(Channel) -> Outcome) -> Report {
    let suppressed = quiet(p, now);
    let mut send = |enabled: bool, channel| {
        if !enabled {
            Outcome::Off
        } else if suppressed {
            Outcome::Suppressed
        } else {
            submit(channel)
        }
    };
    Report {
        in_app: send(p.in_app, Channel::App),
        windows: send(p.windows, Channel::Windows),
        mobile: send(p.mobile, Channel::Mobile),
        on_overlay: send(p.on_overlay, Channel::Overlay),
    }
}

pub fn toast(id: &str, locale: Locale, work: bool) -> windows::core::Result<Outcome> {
    // Report OS acceptance only. Portable builds may not have a registered
    // application identity. Never borrow another program's identity.
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))?;
    if notifier.Setting()? != NotificationSetting::Enabled {
        return Ok(Outcome::Unavailable);
    }
    let text = if work {
        match locale {
            Locale::English => "Processing should finish within a minute.",
            Locale::Japanese => "加工はあと1分以内に完了する見込みです。",
            Locale::TraditionalChinese => "加工預計在 1 分鐘內完成。",
        }
    } else {
        match locale {
            Locale::English => "Test notification",
            Locale::Japanese => "テスト通知",
            Locale::TraditionalChinese => "測試通知",
        }
    };
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(r#"<toast><visual><binding template="ToastGeneric"><text>MMK</text><text>{text}</text></binding></visual></toast>"#)))?;
    notifier.Show(&ToastNotification::CreateToastNotification(&xml)?)?;
    Ok(Outcome::Submitted)
}
