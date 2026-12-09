//! Notices as the desktop's own notifications (Windows' toasts), for those whose rule says so (`Channel::Native`).

use crate::notify::{Channel, Device, Notice, Sink};
use std::collections::HashMap;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

/// Shown in the app's language; none in quiet hours.
pub struct Native(pub AppHandle);

impl Sink for Native {
    fn deliver(&self, n: &Notice, _devices: &HashMap<String, Device>) {
        if n.quiet || !n.channels.contains(&Channel::Native) {
            return;
        }
        let Ok(json) = serde_json::to_string(n) else { return };
        let Ok(shown) = serde_json::from_str::<serde_json::Value>(&crate::notice_for(&self.0, None, &json)) else { return };
        let text = |k: &str| shown.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        if let Err(e) = self.0.notification().builder().title(text("title")).body(text("body")).show() {
            crate::log::warn(format_args!("notify: desktop notification: {e}"));
        }
    }
}
