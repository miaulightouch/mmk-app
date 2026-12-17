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
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub in_app: Outcome,
    pub windows: Outcome,
    pub on_overlay: Outcome,
}

pub fn deliver(p: Desktop, now: u16, mut submit: impl FnMut(Channel) -> Outcome) -> Report {
    let suppressed = p.quiet
        && if p.start < p.end {
            (p.start..p.end).contains(&now)
        } else {
            now >= p.start || now < p.end
        };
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
        on_overlay: send(p.on_overlay, Channel::Overlay),
    }
}

pub fn toast(id: &str, locale: Locale) -> windows::core::Result<Outcome> {
    // Report OS acceptance only. Portable builds may not have a registered
    // application identity. Never borrow another program's identity.
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))?;
    if notifier.Setting()? != NotificationSetting::Enabled {
        return Ok(Outcome::Unavailable);
    }
    let text = match locale {
        Locale::English => "Test notification",
        Locale::Japanese => "テスト通知",
        Locale::TraditionalChinese => "測試通知",
    };
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(r#"<toast><visual><binding template="ToastGeneric"><text>MMK</text><text>{text}</text></binding></visual></toast>"#)))?;
    notifier.Show(&ToastNotification::CreateToastNotification(&xml)?)?;
    Ok(Outcome::Submitted)
}
