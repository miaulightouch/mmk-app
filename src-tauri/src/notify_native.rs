//! Notices as the desktop's own notifications (Windows' toasts), for those whose rule says so (`Channel::Native`).

use crate::notify::{Channel, Device, Notice, Sink, Undelivered};
use std::collections::HashMap;
use std::sync::Once;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

/// Shown in the app's language; none in quiet hours.
pub struct Native(pub AppHandle);

impl Sink for Native {
    fn channel(&self) -> Channel {
        Channel::Native
    }

    fn deliver(
        &self,
        n: &Notice,
        _devices: &HashMap<String, Device>,
        _targets: Option<&[String]>,
    ) -> Result<(), Undelivered> {
        if n.quiet || !n.channels.contains(&Channel::Native) {
            return Ok(());
        }
        static NAMED: Once = Once::new();
        NAMED.call_once(|| name_sender(&self.0.config().identifier, "MMK"));
        let json = serde_json::to_string(n).map_err(Undelivered::whole)?;
        let shown =
            serde_json::from_str::<serde_json::Value>(&crate::notice_for(&self.0, None, &json))
                .map_err(Undelivered::whole)?;
        let text = |k: &str| {
            shown
                .get(k)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string()
        };
        self.0
            .notification()
            .builder()
            .title(text("title"))
            .body(text("body"))
            .show()
            .map_err(Undelivered::whole)
    }
}

/// Windows shows a toast under the name its sender's id (the app's identifier, as the plugin sets it) is registered
/// with, else under the id itself. MMK is not installed (no shortcut with that id), so the name is put in the
/// current user's registry (`HKCU\Software\Classes\AppUserModelId\<id>`, `DisplayName`), once per run.
#[cfg(windows)]
fn name_sender(id: &str, name: &str) {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (key, value, data) = (
        wide(&format!("Software\\Classes\\AppUserModelId\\{id}")),
        wide("DisplayName"),
        wide(name),
    );
    // SAFETY: the strings are NUL-terminated and outlive the calls; the key opened is closed.
    unsafe {
        let mut h: HKEY = std::ptr::null_mut();
        let made = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut h,
            std::ptr::null_mut(),
        );
        if made != 0 {
            crate::log::warn(format_args!(
                "notify: naming the sender of desktop notifications failed ({made})"
            ));
            return;
        }
        let set = RegSetValueExW(
            h,
            value.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        );
        RegCloseKey(h);
        if set != 0 {
            crate::log::warn(format_args!(
                "notify: naming the sender of desktop notifications failed ({set})"
            ));
        }
    }
}

#[cfg(not(windows))]
fn name_sender(_id: &str, _name: &str) {}
