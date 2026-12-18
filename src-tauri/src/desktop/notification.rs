use crate::meter::field_recording::{Desktop, Locale};
use crate::meter::work::Notice;
use serde::Serialize;
use std::collections::BTreeSet;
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

pub fn toast(
    id: &str,
    locale: Locale,
    notices: &BTreeSet<Notice>,
) -> windows::core::Result<Outcome> {
    // Report OS acceptance only. Portable builds may not have a registered
    // application identity. Never borrow another program's identity.
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))?;
    if notifier.Setting()? != NotificationSetting::Enabled {
        return Ok(Outcome::Unavailable);
    }
    let text = if notices.is_empty() {
        match locale {
            Locale::English => "Test notification",
            Locale::Japanese => "テスト通知",
            Locale::TraditionalChinese => "測試通知",
        }
        .to_owned()
    } else {
        notices
            .iter()
            .map(|kind| match (locale, kind) {
                (Locale::English, Notice::Restock) => "Tracked products are scheduled to restock automatically within a minute.",
                (Locale::Japanese, Notice::Restock) => "追跡商品の自動入荷は1分以内の予定です。",
                (Locale::TraditionalChinese, Notice::Restock) => "追蹤商品預計在 1 分鐘內自動補貨。",
                (Locale::English, Notice::Work) => "Processing should finish within a minute.",
                (Locale::Japanese, Notice::Work) => "加工はあと1分以内に完了する見込みです。",
                (Locale::TraditionalChinese, Notice::Work) => "加工預計在 1 分鐘內完成。",
                (Locale::English, Notice::Quest) => "A quest expires within a minute. Reward not received.",
                (Locale::Japanese, Notice::Quest) => "報酬未受領のクエストが1分以内に期限を迎えます。",
                (Locale::TraditionalChinese, Notice::Quest) => "未領獎的任務即將到期，剩餘時間在 1 分鐘內。",
                (Locale::English, Notice::Daily) => {
                    "Daily missions reset within a minute. Some missions are unfinished or have unclaimed rewards."
                }
                (Locale::Japanese, Notice::Daily) => {
                    "デイリーミッションは1分以内にリセットされます。未達成または報酬未受領のミッションがあります。"
                }
                (Locale::TraditionalChinese, Notice::Daily) => {
                    "每日任務將在 1 分鐘內重置，仍有未完成或未領獎的任務。"
                }
                (Locale::English, Notice::Weekly) => {
                    "Weekly missions reset within a minute. Some missions are unfinished or have unclaimed rewards."
                }
                (Locale::Japanese, Notice::Weekly) => {
                    "ウィークリーミッションは1分以内にリセットされます。未達成または報酬未受領のミッションがあります。"
                }
                (Locale::TraditionalChinese, Notice::Weekly) => {
                    "每週任務將在 1 分鐘內重置，仍有未完成或未領獎的任務。"
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(r#"<toast><visual><binding template="ToastGeneric"><text>MMK</text><text>{text}</text></binding></visual></toast>"#)))?;
    notifier.Show(&ToastNotification::CreateToastNotification(&xml)?)?;
    Ok(Outcome::Submitted)
}
