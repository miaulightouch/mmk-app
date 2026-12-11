//! MMK's settings (`config.json`), the UI's preferences (`prefs.json`), and how each is kept ([`KeptFile`]).
use crate::engine::Keep;
use crate::msg::Msg;
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The game server's port, as the settings start with.
pub const GAME_PORT: u16 = 16000;
/// The game's executable: capture runs while it does.
pub const GAME_EXE: &str = "MabinogiMobile.exe";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// The game's service followed: "auto" (the client running), "tw" or "jp" (`region`). Read at start; changing
    /// it starts MMK again.
    pub region: String,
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
    /// too ([`SETTINGS`] says which stay the host's). Turned on or off on this PC only.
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

    /// Which notifications are made, and when (src/notify.rs).
    pub notify: crate::notify::NotifyConfig,
    /// The floating windows over the game (src/overlay.rs).
    pub overlay: crate::overlay::OverlayConfig,
}

/// The barter shop stock page's own choices, kept in each account's profile (`barter.json`) so every device shows the
/// same (any viewer may change them).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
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

/// Display preferences (`prefs.json`). Kept by the app rather than in the window so web clients show the same.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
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

    /// These settings with `changes` (setting name, as in the file, to its new value) put in, every number put back
    /// in range ([`Config::clamped`]). A name that is not a setting, or a value of the wrong type, refuses the whole
    /// change; so does, from a viewer (`remote`), a setting only this PC may change ([`Setting::remote`]).
    pub(crate) fn with_changes(
        &self,
        changes: &serde_json::Map<String, serde_json::Value>,
        remote: bool,
    ) -> Result<Config, Msg> {
        for key in changes.keys() {
            let s = setting(key)
                .ok_or_else(|| Msg::with("err.config.unknownSetting", &[("key", key)]))?;
            if remote && !s.remote {
                return Err(Msg::with("err.config.hostOnlySetting", &[("key", key)]));
            }
        }
        let serde_json::Value::Object(mut all) = serde_json::to_value(self).map_err(Msg::text)?
        else {
            unreachable!("settings are an object")
        };
        all.extend(changes.iter().map(|(k, v)| (k.clone(), v.clone())));
        let next: Config = serde_json::from_value(serde_json::Value::Object(all))
            .map_err(|e| Msg::with("err.config.badValue", &[("e", &e.to_string())]))?;
        Ok(next.clamped())
    }

    /// Whether capture has to start again for `next` to take effect ([`Setting::restarts_capture`]).
    pub(crate) fn restarts_capture(&self, next: &Config) -> bool {
        let (a, b) = (
            serde_json::to_value(self).unwrap_or_default(),
            serde_json::to_value(next).unwrap_or_default(),
        );
        SETTINGS
            .iter()
            .filter(|s| s.restarts_capture)
            .any(|s| a.get(s.key) != b.get(s.key))
    }

    /// What a viewer is shown: nothing about this PC's adapters, nor the keys.
    pub(crate) fn for_viewer(mut self) -> Self {
        (self.device, self.device_description) = (None, None);
        (self.web_key, self.web_admin_key) = (String::new(), String::new());
        self
    }

    /// The folder recordings are saved to: `capture_dir`, or `default` (`captures` in the data folder) if none.
    pub(crate) fn captures_dir(&self, default: &Path) -> PathBuf {
        if self.capture_dir.is_empty() {
            default.to_path_buf()
        } else {
            PathBuf::from(&self.capture_dir)
        }
    }

    pub(crate) fn keep(&self) -> Keep {
        match self.capture_limit_by {
            LimitBy::Days => Keep::Days(self.capture_days.max(1)),
            LimitBy::Count => Keep::Count(self.capture_count.max(1) as usize),
        }
    }
}

/// One of the settings, by its name in the file.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub key: &'static str,
    /// A viewer opened with the admin key may change it. Not: what could lock the viewer out or reach beyond the app
    /// (the remote view itself: on, port, keys, https, admin mode; the adapter, which a viewer is not shown; the
    /// recordings: what is kept and where, files are deleted there; the extensions: code that runs in MMK), and the
    /// floating windows on this PC's own screen.
    pub remote: bool,
    /// Capture starts again when it changes: what is captured (the adapter, the port). The recording's settings are
    /// not among them: a capture running follows them (`Engine::apply`, `Recorder::follow`).
    pub restarts_capture: bool,
}

const fn s(key: &'static str, remote: bool, restarts_capture: bool) -> Setting {
    Setting {
        key,
        remote,
        restarts_capture,
    }
}

/// Every setting of [`Config`], once (a test checks the list against the struct, so one added there fails until it
/// is listed here).
pub const SETTINGS: &[Setting] = &[
    s("region", true, false),
    s("device", false, true),
    s("deviceDescription", false, false),
    s("deviceManual", false, true),
    s("port", true, true),
    s("idleSecs", true, false),
    s("throttleUi", true, false),
    s("chartStep", true, false),
    s("chartActors", true, false),
    s("gpuAcceleration", true, false),
    s("historyDays", true, false),
    s("recordFields", true, false),
    s("saveCaptures", false, false),
    s("captureLimitBy", false, false),
    s("captureDays", false, false),
    s("captureCount", false, false),
    s("captureDir", false, false),
    s("webEnabled", false, false),
    s("webPort", false, false),
    s("webKey", false, false),
    s("webTailscale", false, false),
    s("webAdmin", false, false),
    s("webAdminKey", false, false),
    s("closeAction", true, false),
    s("startInTray", true, false),
    s("language", true, false),
    s("extensions", false, false),
    s("extensionsOff", false, false),
    s("extensionOrder", false, false),
    s("notify", true, false),
    s("overlay", false, false),
];

fn setting(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.key == key)
}

/// A JSON file MMK keeps ([`crate::fs::load_json`]) and what it holds now.
pub struct KeptFile<T> {
    /// Names it in the log.
    what: &'static str,
    value: Mutex<T>,
    /// It was there but could not be opened at start: not written over this run.
    unreadable: bool,
    /// Its writes: an older value is never left on disk after a newer one, and no lock is held while writing.
    file: crate::fs::Writer,
}

impl<T: Serialize + DeserializeOwned + Default> KeptFile<T> {
    /// What `path` holds; `T`'s default when nothing could be read (logged; a file of another shape is set aside).
    pub fn load(path: PathBuf, what: &'static str, found: &crate::fs::Found) -> Self {
        let kept = crate::fs::load_json::<T>(what, &path, found);
        let unreadable = !kept.writable();
        Self {
            what,
            value: Mutex::new(kept.or_default()),
            unreadable,
            file: crate::fs::Writer::new(path),
        }
    }

    /// What it holds now. Held briefly: nothing else is locked, and no file touched, while it is.
    pub fn lock(&self) -> parking_lot::MutexGuard<'_, T> {
        self.value.lock()
    }

    /// Someone holds it now (the watchdog's report of a stuck window thread).
    pub fn is_locked(&self) -> bool {
        self.value.is_locked()
    }

    pub fn path(&self) -> &Path {
        self.file.path()
    }

    /// Write what it holds now. Refused (and logged) when the file could not be opened at start. Saves at once leave
    /// the value taken last on disk ([`crate::fs::Writer`]).
    pub fn save(&self) -> Result<(), Msg> {
        if self.unreadable {
            crate::log::warn(format_args!(
                "{}: {} could not be opened at start; not written over",
                self.what,
                self.path().display()
            ));
            return Err(Msg::key("err.config.unreadable"));
        }
        let (n, bytes) = {
            let v = self.value.lock();
            (
                self.file.ticket(),
                serde_json::to_vec_pretty(&*v).map_err(Msg::text)?,
            )
        };
        self.file.write(n, bytes).map_err(|e| {
            crate::log::warn(format_args!(
                "{}: {}: {e}",
                self.what,
                self.path().display()
            ));
            Msg::text(e)
        })
    }
}

#[cfg(test)]
mod remote_tests {
    use super::*;

    fn changes(v: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
        let serde_json::Value::Object(m) = v else {
            panic!("not an object")
        };
        m
    }

    #[test]
    fn every_setting_is_listed_once() {
        let serde_json::Value::Object(all) = serde_json::to_value(Config::default()).unwrap()
        else {
            panic!()
        };
        let mut file: Vec<&str> = all.keys().map(String::as_str).collect();
        let mut listed: Vec<&str> = SETTINGS.iter().map(|s| s.key).collect();
        file.sort_unstable();
        listed.sort_unstable();
        assert_eq!(
            listed, file,
            "SETTINGS must list each of Config's fields once"
        );
    }

    #[test]
    fn a_viewer_cannot_change_the_remote_view_the_adapter_the_recordings_the_extensions_or_the_windows()
     {
        let current = Config::default();
        for key in [
            "webEnabled",
            "webPort",
            "webKey",
            "webTailscale",
            "webAdmin",
            "webAdminKey",
            "device",
            "deviceDescription",
            "deviceManual",
            "saveCaptures",
            "captureLimitBy",
            "captureDays",
            "captureCount",
            "captureDir",
            "extensions",
            "extensionsOff",
            "extensionOrder",
            "overlay",
        ] {
            let value = serde_json::to_value(&current).unwrap()[key].clone();
            let one = changes(serde_json::json!({ key: value }));
            assert!(current.with_changes(&one, true).is_err(), "{key}");
            assert!(current.with_changes(&one, false).is_ok(), "{key}");
        }
        let next = current
            .with_changes(
                &changes(serde_json::json!({ "idleSecs": 30.0, "historyDays": 5, "closeAction": "exit" })),
                true,
            )
            .unwrap();
        let want = Config {
            idle_secs: 30.0,
            history_days: 5,
            close_action: CloseAction::Exit,
            ..current.clone()
        };
        assert_eq!(
            serde_json::to_value(&next).unwrap(),
            serde_json::to_value(&want).unwrap()
        );
    }

    /// Only what was changed changes: two forms loaded at once and saved one after the other keep both changes.
    #[test]
    fn changes_from_two_forms_do_not_undo_each_other() {
        let start = Config::default();
        let a = start
            .with_changes(&changes(serde_json::json!({ "idleSecs": 30.0 })), false)
            .unwrap();
        let b = a
            .with_changes(&changes(serde_json::json!({ "historyDays": 5 })), true)
            .unwrap();
        assert_eq!((b.idle_secs, b.history_days), (30.0, 5));
    }

    #[test]
    fn an_unknown_setting_or_a_value_of_the_wrong_type_refuses_the_whole_change() {
        let c = Config::default();
        assert!(
            c.with_changes(
                &changes(serde_json::json!({ "idleSecs": 30.0, "nope": 1 })),
                false
            )
            .is_err()
        );
        assert!(
            c.with_changes(&changes(serde_json::json!({ "idleSecs": "long" })), false)
                .is_err()
        );
        // Numbers are put back in range.
        let n = c
            .with_changes(&changes(serde_json::json!({ "idleSecs": 100000.0 })), false)
            .unwrap();
        assert_eq!(n.idle_secs, 600.0);
    }

    #[test]
    fn capture_starts_again_only_for_what_it_uses() {
        let c = Config::default();
        let with = |v| c.with_changes(&changes(v), false).unwrap();
        assert!(c.restarts_capture(&with(serde_json::json!({ "port": 16001 }))));
        assert!(c.restarts_capture(&with(serde_json::json!({ "deviceManual": true }))));
        assert!(c.restarts_capture(&with(serde_json::json!({ "device": "nic" }))));
        assert!(!c.restarts_capture(&with(serde_json::json!({ "idleSecs": 30.0 }))));
        // The recording follows its settings while capture goes on (`Engine::apply`, `Recorder::follow`).
        // An absolute folder of the system running the test: another is cleared as it is taken (`capture_dir`).
        let dir = std::env::temp_dir().join("captures-elsewhere");
        for v in [
            serde_json::json!({ "captureDays": 3 }),
            serde_json::json!({ "captureCount": 3 }),
            serde_json::json!({ "captureLimitBy": "count" }),
            serde_json::json!({ "saveCaptures": !c.save_captures }),
            serde_json::json!({ "captureDir": dir }),
        ] {
            let after = with(v.clone());
            assert_ne!(
                serde_json::to_value(&after).unwrap(),
                serde_json::to_value(&c).unwrap(),
                "{v} changes the settings"
            );
            assert!(!c.restarts_capture(&after), "{v}");
        }
        // The settings that only notices use (the change seen restarting capture in 0.1.0 399f607).
        let mut notify = c.notify.clone();
        notify.enabled = !notify.enabled;
        assert!(!c.restarts_capture(&with(serde_json::json!({ "notify": notify }))));
        assert!(!c.restarts_capture(&c.clone()));
    }

    #[test]
    fn a_kept_file_is_written_newest_last_and_not_over_one_that_could_not_be_opened() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("n.json");
        let k = std::sync::Arc::new(KeptFile::<u32>::load(
            path.clone(),
            "test",
            &crate::fs::Found::default(),
        ));
        std::thread::scope(|s| {
            for i in 1..=50u32 {
                let k = k.clone();
                s.spawn(move || {
                    {
                        let mut v = k.lock();
                        *v = (*v).max(i);
                    }
                    k.save().unwrap();
                });
            }
        });
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "50");
        // A folder in its place: not opened, not written.
        let p2 = d.path().join("dir.json");
        std::fs::create_dir(&p2).unwrap();
        let k2 = KeptFile::<u32>::load(p2.clone(), "test", &crate::fs::Found::default());
        *k2.lock() = 3;
        assert!(k2.save().is_err());
        assert!(p2.is_dir());
    }
}
