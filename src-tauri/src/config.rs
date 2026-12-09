//! MMK's settings (`config.json`) and the UI's preferences kept with them.
use crate::engine::Keep;
use crate::log;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The game server's port, as the settings start with.
pub const GAME_PORT: u16 = 16000;
/// The game's executable: capture runs while it does.
pub const GAME_EXE: &str = "MabinogiMobile.exe";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// The game's service followed: "auto" (the client running), "tw" or "jp" (`region`). Read at start; changing
    /// it starts MMK again.
    pub region: String,
    /// The service followed last ("tw", "jp"): auto follows it while no client runs.
    pub last_region: String,
    /// Npcap device name (\Device\NPF_{…}).
    pub device: Option<String>,
    pub device_description: Option<String>,
    /// `device` was picked by hand; otherwise the adapter is detected each time the game starts.
    pub device_manual: bool,
    pub port: u16,
    pub idle_secs: f64,
    /// Update the UI at most 10 times a second (`engine::EMIT_MIN`).
    pub throttle_ui: bool,
    /// Chart resolution, seconds per point (0.1–1).
    pub chart_step: f64,
    /// How many actors the live chart draws (have timelines), besides our own character.
    pub chart_actors: u32,
    /// Let the WebView draw with the GPU: smoother, but its GPU process takes some 100 MB more. Read at
    /// start only.
    pub gpu_acceleration: bool,
    /// Days saved fights are kept.
    pub history_days: u32,
    /// Also record fights in open-world fields.
    pub record_fields: bool,

    /// Keep a .pcap of every live capture (for checking results afterwards).
    pub save_captures: bool,
    /// How old recordings are cleaned up: by age (`captureDays`) or by number (`captureCount`).
    pub capture_limit_by: LimitBy,
    pub capture_days: u32,
    pub capture_count: u32,
    /// Folder recordings are saved to (an absolute path); empty: `captures` in the data folder. Older
    /// recordings in it are deleted as `capture_limit_by` says, so it should hold recordings only.
    pub capture_dir: String,

    /// Serve the meter to other devices (see `web`).
    pub web_enabled: bool,
    pub web_port: u16,
    /// Key web clients need; made on first start.
    pub web_key: String,
    /// Also serve over https on the tailnet, with Tailscale's certificate (src/tailscale.rs); off until turned on.
    pub web_tailscale: bool,
    /// Admin mode: a viewer opened with the admin key (`web_admin_key`, not the view key) can change the app's settings
    /// too (`for_remote` says which stay the host's). Turned on or off on this PC only.
    pub web_admin: bool,
    /// The admin key; made when admin mode is first turned on. Never sent to a viewer.
    pub web_admin_key: String,

    /// What closing the window does.
    pub close_action: CloseAction,
    /// Start in the tray, without the window.
    pub start_in_tray: bool,
    /// The language of the tray menu; the window follows it too (a viewer in another browser chooses its own).
    pub language: Language,
    /// Load the extensions in the `extensions` folder of the data folder (src/ext.rs). Read at start only.
    pub extensions: bool,
    /// Extensions not to load, by id: listed in the settings, turned off. Read at start only.
    pub extensions_off: Vec<String>,
    /// The order the extensions' preprocessors and middleware run in, by `<extension id>/<hook id>`: those listed
    /// first, the others after in load order.
    pub extension_order: mmk_ext::host::Order,

    /// How the meter is shown; None until the UI first saves them.
    pub prefs: Option<Prefs>,
    /// The barter shops followed; None until the UI first saves it (then a device may bring what it remembered).
    pub barter: Option<BarterTrack>,
    /// Which notifications are made, and when (src/notify.rs).
    pub notify: crate::notify::NotifyConfig,
    /// The floating windows over the game (src/overlay.rs).
    pub overlay: crate::overlay::OverlayConfig,
}

/// The barter shop stock page's own choices, kept here so every device shows the same (any viewer may change them).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct BarterTrack {
    /// Products followed, by key.
    pub tracked: Vec<u32>,
    /// The shops' order, by key; shops not listed go after.
    pub order: Vec<u32>,
    /// Shops grouped by area.
    pub by_area: bool,
    /// The order of the materials the shops' products need, by id; those not listed go after.
    pub need_order: Vec<String>,
}

impl Default for BarterTrack {
    fn default() -> Self {
        Self {
            tracked: vec![],
            order: vec![],
            by_area: true,
            need_order: vec![],
        }
    }
}

/// Display preferences. Kept here rather than in the window so web clients show the same.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub show_pets: bool,
    pub smooth_secs: f64,
    /// cjk or en.
    #[cfg_attr(test, ts(type = "'cjk' | 'en'"))]
    pub units: String,
    /// Characters marked as our own by hand.
    pub self_names: Vec<String>,
    /// Fight analysis: pets and companions counted in their owner's row.
    pub fold_pets: bool,
    /// Fight analysis: in a list of over a dozen, rows under 1% are left out until asked for.
    pub hide_small: bool,
    /// Daily and weekly missions: those needing a membership the account lacks are left out.
    pub hide_membership_missions: bool,
    /// The character page: moneys of the wallet not shown (`MoneyStockState.money`); one not listed is shown.
    pub hidden_moneys: Vec<u32>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            show_pets: true,
            smooth_secs: 1.0,
            units: "cjk".into(),
            self_names: vec![],
            fold_pets: true,
            hide_small: true,
            hide_membership_missions: false,
            hidden_moneys: vec![],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum LimitBy {
    #[default]
    Days,
    Count,
}

/// What closing the window does: close it and keep running in the tray (capturing, recording fights and
/// serving other devices, with no WebView left running), or quit MMK.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum CloseAction {
    #[default]
    Tray,
    Exit,
}

/// The language the UI is shown in; `auto` follows the system's, `region` the game's service (台版 正體中文, 日版 日本語).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum Language {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "region")]
    Region,
    #[serde(rename = "zh-TW")]
    ZhTw,
    #[serde(rename = "ja")]
    Ja,
    #[serde(rename = "en")]
    En,
}

impl Language {
    /// What `Auto` and `Region` stand for: the language of the service followed (`region`: "jp" is Japanese, any
    /// other 正體中文), or the one Windows is shown in (any Chinese is 正體中文; English for the rest).
    pub fn resolved(self, region: &str) -> Self {
        match self {
            Self::Region => return if region == "jp" { Self::Ja } else { Self::ZhTw },
            Self::Auto => {}
            _ => return self,
        }
        #[cfg(windows)]
        {
            // SAFETY: no arguments; returns a language id.
            let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
            match id & 0x3ff {
                0x04 => return Self::ZhTw,
                0x11 => return Self::Ja,
                _ => {}
            }
        }
        Self::En
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            region: crate::region::AUTO.into(),
            last_region: String::new(),
            device: None,
            device_description: None,
            device_manual: false,
            port: GAME_PORT,
            idle_secs: 20.0,
            throttle_ui: true,
            chart_step: 1.0,
            chart_actors: mmk_meter::view::TIMELINE_ACTORS as u32,
            gpu_acceleration: false,
            history_days: 30,
            record_fields: false,
            save_captures: cfg!(debug_assertions),
            capture_limit_by: LimitBy::Days,
            capture_days: 7,
            capture_count: 200,
            capture_dir: String::new(),
            web_enabled: false,
            web_port: 16800,
            web_tailscale: false,
            web_admin: false,
            web_admin_key: String::new(),
            web_key: String::new(),
            close_action: CloseAction::Tray,
            start_in_tray: false,
            language: Language::Auto,
            extensions: false,
            extensions_off: vec![],
            extension_order: Default::default(),
            prefs: None,
            barter: None,
            notify: Default::default(),
            overlay: Default::default(),
        }
    }
}

pub(crate) fn step_ms(step: f64) -> u32 {
    (step.clamp(0.1, 1.0) * 1000.0).round() as u32
}

impl Config {
    /// Every number within the range the settings page allows; a recordings folder that is not an absolute path left out.
    pub(crate) fn clamped(mut self) -> Self {
        if crate::region::known(&self.region).is_none() {
            self.region = crate::region::AUTO.into();
        }
        self.region = self.region.to_lowercase();
        self.last_region = crate::region::known(&self.last_region)
            .unwrap_or_default()
            .into();
        self.port = self.port.max(1);
        self.idle_secs = if self.idle_secs.is_finite() {
            self.idle_secs.clamp(1.0, 600.0)
        } else {
            20.0
        };
        self.chart_step = if self.chart_step.is_finite() {
            self.chart_step.clamp(0.1, 1.0)
        } else {
            1.0
        };
        self.chart_actors = self
            .chart_actors
            .clamp(1, mmk_meter::view::MAX_ACTORS as u32);
        self.history_days = self.history_days.clamp(1, 3650);
        self.capture_days = self.capture_days.clamp(1, 365);
        self.capture_count = self.capture_count.clamp(1, 10_000);
        self.web_port = self.web_port.max(1024);
        // A relative path would depend on where MMK was started from.
        self.capture_dir = self.capture_dir.trim().to_string();
        if !Path::new(&self.capture_dir).is_absolute() {
            self.capture_dir.clear();
        }
        self.notify = self.notify.clamped();
        self.overlay = self.overlay.clamped();
        self
    }

    /// The key that opens the server as an admin: none while admin mode is off.
    pub(crate) fn admin_key(&self) -> &str {
        if self.web_admin {
            &self.web_admin_key
        } else {
            ""
        }
    }

    /// These settings as a viewer may save them over `current`: what could lock the viewer out or reach beyond the
    /// app stays as it is. That is the remote view itself (on, port, keys, https, and admin mode), the adapter
    /// (not shown to a viewer, so not sent back either), the recordings (what is kept and where; files are
    /// deleted there) and the extensions (code that runs in MMK).
    pub(crate) fn for_remote(mut self, current: &Config) -> Self {
        let c = current.clone();
        (
            self.web_enabled,
            self.web_port,
            self.web_key,
            self.web_tailscale,
        ) = (c.web_enabled, c.web_port, c.web_key, c.web_tailscale);
        (self.web_admin, self.web_admin_key) = (c.web_admin, c.web_admin_key);
        (self.device, self.device_description, self.device_manual) =
            (c.device, c.device_description, c.device_manual);
        (
            self.save_captures,
            self.capture_limit_by,
            self.capture_days,
            self.capture_count,
            self.capture_dir,
        ) = (
            c.save_captures,
            c.capture_limit_by,
            c.capture_days,
            c.capture_count,
            c.capture_dir,
        );
        (self.extensions, self.extensions_off, self.extension_order) =
            (c.extensions, c.extensions_off, c.extension_order);
        // Windows on the host's own screen.
        self.overlay = c.overlay;
        self
    }

    pub(crate) fn keep(&self) -> Keep {
        match self.capture_limit_by {
            LimitBy::Days => Keep::Days(self.capture_days.max(1)),
            LimitBy::Count => Keep::Count(self.capture_count.max(1) as usize),
        }
    }
}

/// The saved settings. A value that cannot be read (of another type, from another version) falls back
/// to its default alone, keeping the others; a file that cannot be read at all is set aside as
/// `config.json.bad` rather than written over.
pub(crate) fn load_config(path: &Path) -> Config {
    let Ok(bytes) = std::fs::read(path) else {
        return Config::default();
    };
    let file = match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(serde_json::Value::Object(m)) => m,
        _ => {
            let _ = std::fs::copy(path, path.with_extension("json.bad"));
            log::warn(format_args!(
                "config: unreadable, set aside as config.json.bad"
            ));
            return Config::default();
        }
    };
    let serde_json::Value::Object(mut kept) = serde_json::to_value(Config::default()).unwrap()
    else {
        unreachable!()
    };
    for (k, v) in file {
        let mut trial = kept.clone();
        trial.insert(k.clone(), v.clone());
        if serde_json::from_value::<Config>(serde_json::Value::Object(trial)).is_ok() {
            kept.insert(k, v);
        } else {
            log::warn(format_args!(
                "config: {k} could not be read, using its default"
            ));
        }
    }
    serde_json::from_value(serde_json::Value::Object(kept)).unwrap_or_default()
}

#[cfg(test)]
mod remote_tests {
    use super::*;

    #[test]
    fn a_viewer_cannot_change_the_remote_view_the_adapter_the_recordings_or_the_extensions() {
        let current = Config {
            web_enabled: true,
            web_port: 16800,
            web_key: "key".into(),
            web_tailscale: true,
            web_admin: true,
            web_admin_key: "admin".into(),
            device: Some("dev".into()),
            device_description: Some("Ethernet".into()),
            device_manual: true,
            save_captures: true,
            capture_dir: "D:\\captures".into(),
            extensions: true,
            extensions_off: vec!["a".into()],
            ..Config::default()
        };
        // What a viewer sends back: the adapter and key were hidden from it, and it flips every guarded setting.
        let sent = Config {
            web_enabled: false,
            web_port: 2000,
            web_key: String::new(),
            web_tailscale: false,
            web_admin: false,
            web_admin_key: String::new(),
            device: None,
            device_description: None,
            device_manual: false,
            save_captures: false,
            capture_limit_by: LimitBy::Count,
            capture_days: 1,
            capture_count: 1,
            capture_dir: "C:\\Windows".into(),
            extensions: false,
            extensions_off: vec![],
            idle_secs: 30.0,
            history_days: 5,
            close_action: CloseAction::Exit,
            ..current.clone()
        };
        let kept = sent.for_remote(&current);
        let want = Config {
            idle_secs: 30.0,
            history_days: 5,
            close_action: CloseAction::Exit,
            ..current.clone()
        };
        assert_eq!(
            serde_json::to_value(&kept).unwrap(),
            serde_json::to_value(&want).unwrap()
        );
    }
}
