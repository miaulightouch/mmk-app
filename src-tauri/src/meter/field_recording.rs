//! Shared application settings and the preferences used at settlement.
use super::encounters::Encounter;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tempfile::NamedTempFile;

const SETTINGS: &str = "settings.json";
const MASTER: &str = "automatic-history.json";
const FILE_NAME: &str = "field-recording.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingError {
    Unavailable,
    ReadFailed,
    Invalid,
    WriteFailed,
    UnsupportedVersion,
    Conflict,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Preferences {
    automatic: Result<bool, SettingError>,
    field: Result<bool, SettingError>,
}

impl Preferences {
    pub(crate) fn automatic_allowed(self) -> bool {
        self.automatic == Ok(true)
    }
    pub(crate) fn allows_history(self, encounter: &Encounter) -> Result<bool, SettingError> {
        if !self.automatic? {
            Ok(false)
        } else if encounter.passes_field_filter(false) {
            Ok(true)
        } else {
            self.field
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locale {
    #[serde(rename = "zh-TW")]
    TraditionalChinese,
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "en")]
    English,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Desktop {
    pub tray: bool,
    pub overlay: bool,
    #[serde(default)]
    pub minimap: bool,
    pub corner: Corner,
    pub in_app: bool,
    pub windows: bool,
    pub on_overlay: bool,
    #[serde(default)]
    pub mobile: bool,
    pub quiet: bool,
    pub start: u16,
    pub end: u16,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            tray: false,
            overlay: false,
            minimap: false,
            corner: Corner::TopRight,
            in_app: false,
            windows: false,
            on_overlay: false,
            mobile: false,
            quiet: false,
            start: 22 * 60,
            end: 7 * 60,
        }
    }
}

impl Desktop {
    pub fn valid(self) -> bool {
        self.start < 1440 && self.end < 1440 && (!self.quiet || self.start != self.end)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct SettingsValues {
    pub desktop: Desktop,
    pub locale: Option<Locale>,
    pub automatic: bool,
    pub field: bool,
}

impl TryFrom<serde_json::Value> for SettingsValues {
    type Error = SettingError;

    fn try_from(json: serde_json::Value) -> Result<Self, Self::Error> {
        if !json
            .as_object()
            .is_some_and(|fields| fields.len() == 4 && fields.contains_key("desktop"))
        {
            return Err(SettingError::Invalid);
        }
        let parsed = Settings::decode(&json);
        Ok(Self {
            desktop: parsed.desktop?,
            locale: parsed.locale?,
            automatic: parsed.history.automatic?,
            field: parsed.history.field?,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct SettingsRead {
    values: SettingsValues,
    invalid: Vec<&'static str>,
    blocked: Option<SettingError>,
}

#[derive(Clone, Copy)]
struct Settings {
    desktop: Result<Desktop, SettingError>,
    locale: Result<Option<Locale>, SettingError>,
    history: Preferences,
}

impl Settings {
    fn failed(error: SettingError) -> Self {
        Self {
            desktop: Err(error),
            locale: Err(error),
            history: Preferences {
                automatic: Err(error),
                field: Err(error),
            },
        }
    }

    fn read(directory: Option<&Path>) -> Self {
        let Some(dir) = directory else {
            return Self::failed(SettingError::Unavailable);
        };
        let data = match fs::read(dir.join(SETTINGS)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Self {
                    desktop: Ok(Desktop::default()),
                    locale: Ok(None),
                    history: Preferences {
                        automatic: Self::legacy(dir, MASTER, true),
                        field: Self::legacy(dir, FILE_NAME, false),
                    },
                };
            }
            Err(_) => return Self::failed(SettingError::ReadFailed),
        };
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(&data) else {
            return Self::failed(SettingError::Invalid);
        };
        match json["version"].as_u64() {
            Some(1 | 2) => (),
            Some(_) => return Self::failed(SettingError::UnsupportedVersion),
            None => return Self::failed(SettingError::Invalid),
        }
        Self::decode(&json)
    }

    fn decode(json: &serde_json::Value) -> Self {
        Self {
            desktop: if json["version"] == 1 && json.get("desktop").is_none() {
                Ok(Desktop::default())
            } else {
                Desktop::deserialize(&json["desktop"])
                    .ok()
                    .filter(|d| d.valid())
                    .ok_or(SettingError::Invalid)
            },
            locale: json
                .get("locale")
                .filter(|v| v.is_null() || v.is_string())
                .ok_or(SettingError::Invalid)
                .and_then(|v| Option::<Locale>::deserialize(v).map_err(|_| SettingError::Invalid)),
            history: Preferences {
                automatic: json["automatic"].as_bool().ok_or(SettingError::Invalid),
                field: json["field"].as_bool().ok_or(SettingError::Invalid),
            },
        }
    }

    fn legacy(directory: &Path, name: &str, default: bool) -> Result<bool, SettingError> {
        match fs::read(directory.join(name)) {
            Ok(data) => serde_json::from_slice(&data).map_err(|_| SettingError::Invalid),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(default),
            Err(_) => Err(SettingError::ReadFailed),
        }
    }

    fn report(self) -> SettingsRead {
        let mut invalid = Vec::new();
        let mut blocked = None;
        for (name, error) in [
            ("locale", self.locale.err()),
            ("automatic", self.history.automatic.err()),
            ("field", self.history.field.err()),
            ("desktop", self.desktop.err()),
        ] {
            match error {
                Some(SettingError::Invalid) => invalid.push(name),
                Some(e) => blocked = Some(e),
                None => (),
            }
        }
        SettingsRead {
            values: SettingsValues {
                desktop: self.desktop.unwrap_or_default(),
                locale: self.locale.unwrap_or(None),
                automatic: self.history.automatic.unwrap_or(true),
                field: self.history.field.unwrap_or(false),
            },
            invalid,
            blocked,
        }
    }
}

pub struct FieldRecording {
    directory: Option<PathBuf>,
    writer: Mutex<()>,
    committed: Mutex<Settings>,
}

impl FieldRecording {
    pub fn load(directory: Option<PathBuf>) -> Self {
        Self {
            committed: Mutex::new(Settings::read(directory.as_deref())),
            directory,
            writer: Mutex::new(()),
        }
    }

    pub fn read_settings(&self) -> SettingsRead {
        let _writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let settings = Settings::read(self.directory.as_deref());
        *self.committed.lock().unwrap_or_else(|e| e.into_inner()) = settings;
        settings.report()
    }

    // Ingest never takes the writer lock or waits on filesystem operations.
    pub(crate) fn snapshot(&self) -> Preferences {
        self.committed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .history
    }

    pub(crate) fn desktop(&self) -> (Desktop, Option<Locale>) {
        let current = self.committed.lock().unwrap_or_else(|e| e.into_inner());
        (
            current.desktop.unwrap_or_default(),
            current.locale.unwrap_or_default(),
        )
    }

    pub fn enabled(&self) -> Result<bool, SettingError> {
        self.snapshot().field
    }
    pub fn automatic(&self) -> Result<bool, SettingError> {
        self.snapshot().automatic
    }

    pub fn allows_history(&self, encounter: &Encounter) -> Result<bool, SettingError> {
        self.snapshot().allows_history(encounter)
    }

    pub fn set_automatic(&self, enabled: bool) -> Result<(), SettingError> {
        self.update(Change::Automatic(enabled), persist).map(|_| ())
    }

    pub fn set(&self, enabled: bool) -> Result<(), SettingError> {
        self.update(Change::Field(enabled), persist).map(|_| ())
    }

    pub fn apply_settings(
        &self,
        values: SettingsValues,
        baseline: serde_json::Value,
    ) -> Result<SettingsRead, SettingError> {
        self.update(Change::All { values, baseline }, persist)
    }

    pub(crate) fn apply_remote(
        &self,
        values: SettingsValues,
        baseline: serde_json::Value,
        reader: &super::query::CombatReader,
    ) -> Result<SettingsRead, SettingError> {
        self.update(Change::All { values, baseline }, |tmp, path| {
            persist(tmp, path)?;
            // The writer still owns publication. No reader can see the new
            // channels before outstanding shop grants and clicks are retired.
            let delivery = |d: Desktop| {
                (
                    d.in_app,
                    d.windows,
                    d.mobile,
                    d.overlay,
                    d.on_overlay,
                    d.quiet,
                    d.start,
                    d.end,
                )
            };
            if delivery(self.desktop().0) != delivery(values.desktop) {
                reader.work(|w| Some(w.remote_delivery_changed()));
            }
            Ok(())
        })
    }

    fn update(
        &self,
        change: Change,
        replace: impl FnOnce(NamedTempFile, &Path) -> std::io::Result<()>,
    ) -> Result<SettingsRead, SettingError> {
        let directory = self.directory.as_deref().ok_or(SettingError::Unavailable)?;
        let _writer = self.writer.lock().map_err(|_| SettingError::Unavailable)?;
        // Recheck access and version under the writer lock. A single switch
        // can repair itself, never another invalid field.
        let mut next = Settings::read(Some(directory));
        let current = next.report();
        if let Some(error) = current.blocked {
            return Err(error);
        }
        match change {
            Change::All { values, baseline } => {
                // Compare the complete wire snapshot: a newly invalid field
                // can have exactly the same placeholder as the old value.
                if baseline != serde_json::to_value(current).map_err(|_| SettingError::Invalid)? {
                    return Err(SettingError::Conflict);
                }
                if !values.desktop.valid() {
                    return Err(SettingError::Invalid);
                }
                next.desktop = Ok(values.desktop);
                next.locale = Ok(values.locale);
                next.history.automatic = Ok(values.automatic);
                next.history.field = Ok(values.field);
            }
            Change::Automatic(value) => next.history.automatic = Ok(value),
            Change::Field(value) => next.history.field = Ok(value),
        }
        let report = next.report();
        if !report.invalid.is_empty() {
            return Err(SettingError::Invalid);
        }
        let tmp = Self::stage(directory, report.values).map_err(|_| SettingError::WriteFailed)?;
        replace(tmp, &directory.join(SETTINGS)).map_err(|_| SettingError::WriteFailed)?;
        // From this point publication must not fail, even after a panic.
        *self.committed.lock().unwrap_or_else(|e| e.into_inner()) = next;
        Ok(report)
    }

    fn stage(directory: &Path, values: SettingsValues) -> std::io::Result<NamedTempFile> {
        #[derive(Serialize)]
        struct FileSettings {
            version: u32,
            #[serde(flatten)]
            values: SettingsValues,
        }
        fs::create_dir_all(directory)?;
        let mut tmp = NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut tmp, &FileSettings { version: 2, values })?;
        tmp.as_file().sync_all()?;
        Ok(tmp)
    }
}

enum Change {
    All {
        values: SettingsValues,
        baseline: serde_json::Value,
    },
    Automatic(bool),
    Field(bool),
}

fn persist(tmp: NamedTempFile, path: &Path) -> std::io::Result<()> {
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::encounters::{Encounter, Kind};
    use serde_json::json;
    use std::fs;
    use tempfile::tempdir;

    fn encounter(kind: Option<Kind>) -> Encounter {
        Encounter {
            first: 0,
            last: 0,
            hits: 1,
            end: None,
            kind,
        }
    }

    #[test]
    fn defaults_off_and_only_excludes_confirmed_field_history() {
        let root = tempdir().unwrap();
        let dir = root.path().join("settings");
        let load = || FieldRecording::load(Some(dir.clone()));
        let settings = load();
        let field = encounter(Some(Kind::Field));
        assert_eq!(settings.enabled(), Ok(false));
        assert_eq!(settings.allows_history(&field), Ok(false));
        assert_eq!(
            settings.allows_history(&encounter(Some(Kind::Boss))),
            Ok(true)
        );
        assert_eq!(settings.allows_history(&encounter(None)), Ok(true));
        settings.set(true).unwrap();
        assert_eq!(settings.allows_history(&field), Ok(true));
        let restarted = load();
        assert_eq!(restarted.enabled(), Ok(true));
        let unrelated = dir.join("other.json");
        fs::write(&unrelated, r#"{"other":7}"#).unwrap();
        restarted.set(false).unwrap();
        assert_eq!(restarted.enabled(), Ok(false));
        assert_eq!(load().allows_history(&field), Ok(false));
        assert_eq!(fs::read_to_string(unrelated).unwrap(), r#"{"other":7}"#);
    }

    #[test]
    fn invalid_preference_is_visible_and_recoverable_without_filtering_unknowns() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("field-recording.json");
        let load = || FieldRecording::load(Some(dir.path().to_owned()));
        fs::write(&path, r#"{"broken":"private-value"}"#).unwrap();
        let settings = load();
        assert_eq!(settings.enabled(), Err(SettingError::Invalid));
        assert_eq!(
            settings.allows_history(&encounter(Some(Kind::Field))),
            Err(SettingError::Invalid)
        );
        assert_eq!(settings.allows_history(&encounter(None)), Ok(true));
        assert_eq!(
            settings.allows_history(&encounter(Some(Kind::Boss))),
            Ok(true)
        );
        assert_eq!(
            serde_json::to_string(&settings.enabled().unwrap_err()).unwrap(),
            r#""invalid""#
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            r#"{"broken":"private-value"}"#
        );
        settings.set(false).unwrap();
        assert_eq!(settings.enabled(), Ok(false));
        assert_eq!(load().enabled(), Ok(false));
    }

    #[test]
    fn failed_persistence_keeps_the_committed_value_and_reports_no_path() {
        let dir = tempdir().unwrap();
        let folder = dir.path().join("settings");
        let load = || FieldRecording::load(Some(folder.clone()));
        let settings = load();
        settings.set(true).unwrap();
        // Block the replace but still allow the writer to read and merge.
        use std::os::windows::fs::OpenOptionsExt;
        let path = folder.join("settings.json");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        let error = settings.set(false).unwrap_err();
        assert_eq!(serde_json::to_string(&error).unwrap(), r#""writeFailed""#);
        assert_eq!(settings.enabled(), Ok(true));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        drop(held);
        assert_eq!(load().enabled(), Ok(true));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_eq!(load().enabled(), Err(SettingError::ReadFailed));
        let unavailable = FieldRecording::load(None);
        assert_eq!(unavailable.enabled(), Err(SettingError::Unavailable));
        assert_eq!(unavailable.set(true), Err(SettingError::Unavailable));
    }

    #[test]
    fn settings_read_legacy_and_versioned() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let s = FieldRecording::load(Some(root.to_owned()));
        let read = s.read_settings();
        assert!(read.values.automatic);
        assert!(!read.values.field);
        assert!(read.values.locale.is_none());
        assert!(read.invalid.is_empty());
        assert!(read.blocked.is_none());
        assert_eq!(fs::read_dir(root).unwrap().count(), 0);
        fs::write(root.join(MASTER), "false").unwrap();
        let read = s.read_settings();
        assert!(!read.values.automatic && !read.values.field);
        fs::write(root.join(FILE_NAME), "true").unwrap();
        let read = s.read_settings();
        assert!(!read.values.automatic && read.values.field);
        fs::remove_file(root.join(MASTER)).unwrap();
        let read = s.read_settings();
        assert!(read.values.automatic && read.values.field);
        assert!(!root.join("settings.json").exists());

        fs::write(
            root.join("settings.json"),
            r#"{"version":1,"locale":"ja","automatic":false,"field":false}"#,
        )
        .unwrap();
        let read = s.read_settings();
        assert_eq!(
            serde_json::to_value(read).unwrap(),
            serde_json::json!({
                "values":{"locale":"ja","automatic":false,"field":false,"desktop":Desktop::default()},
                "invalid":[], "blocked":null
            })
        );
        assert_eq!(s.automatic(), Ok(false));
        assert_eq!(s.enabled(), Ok(false));
    }

    #[test]
    fn settings_invalid_is_explicit() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(dir.path().join(FILE_NAME), "true").unwrap();
        let s = FieldRecording::load(Some(dir.path().to_owned()));
        let check = |content: &str| {
            fs::write(&path, content).unwrap();
            let read = serde_json::to_value(s.read_settings()).unwrap();
            assert_eq!(read["blocked"], serde_json::Value::Null);
            read["invalid"].clone()
        };
        assert_eq!(
            check(r#"{"version":1,"automatic":false,"field":true}"#),
            json!(["locale"])
        );
        assert_eq!(s.automatic(), Ok(false));
        assert_eq!(
            check(r#"{"version":1,"locale":{"ja":null},"automatic":false,"field":true}"#),
            json!(["locale"])
        );
        assert_eq!(
            check(r#"{"version":1,"locale":"private","automatic":true,"field":false}"#),
            json!(["locale"])
        );
        assert_eq!(
            check(r#"{"version":1,"locale":null,"automatic":true,"field":false}"#),
            json!([])
        );
        assert_eq!(
            check(r#"{"version":1,"locale":"en","automatic":true,"field":1}"#),
            json!(["field"])
        );
        assert_eq!(s.enabled(), Err(SettingError::Invalid));
        assert_eq!(s.allows_history(&encounter(None)), Ok(true));
        assert_eq!(s.allows_history(&encounter(Some(Kind::Boss))), Ok(true));
        assert_eq!(
            s.allows_history(&encounter(Some(Kind::Field))),
            Err(SettingError::Invalid)
        );
        assert_eq!(
            check(r#"{"version":1,"locale":"zh-TW","automatic":"false","field":true}"#),
            json!(["automatic"])
        );
        assert_eq!(s.enabled(), Ok(true));
        assert_eq!(
            s.allows_history(&encounter(None)),
            Err(SettingError::Invalid)
        );
        assert_eq!(
            check(r#"{"version":1,"locale":"en""#),
            json!(["locale", "automatic", "field", "desktop"])
        );
        assert_eq!(s.enabled(), Err(SettingError::Invalid));
        fs::write(
            &path,
            r#"{"version":3,"locale":"en","automatic":true,"field":true}"#,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(s.read_settings()).unwrap()["blocked"],
            "unsupportedVersion"
        );
        assert_eq!(s.automatic(), Err(SettingError::UnsupportedVersion));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_eq!(
            serde_json::to_value(s.read_settings()).unwrap()["blocked"],
            "readFailed"
        );
        assert_eq!(s.enabled(), Err(SettingError::ReadFailed));
        assert_eq!(
            serde_json::to_value(FieldRecording::load(None).read_settings()).unwrap()["blocked"],
            "unavailable"
        );
    }

    #[test]
    fn settings_apply_rejects_a_draft_after_a_single_switch_write() {
        let dir = tempdir().unwrap();
        let s = FieldRecording::load(Some(dir.path().to_owned()));
        let baseline = s.read_settings();
        let draft = SettingsValues {
            locale: Some(Locale::Japanese),
            ..baseline.values
        };
        s.set_automatic(false).unwrap();
        let path = dir.path().join(SETTINGS);
        let before = fs::read(&path).unwrap();
        let error = s.apply_settings(draft, json!(baseline)).unwrap_err();
        assert_eq!(serde_json::to_value(error).unwrap(), "conflict");
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(s.automatic(), Ok(false));
        let latest = s.read_settings();
        let merged = SettingsValues {
            locale: draft.locale,
            ..latest.values
        };
        let applied = s.apply_settings(merged, json!(latest)).unwrap();
        assert!(!applied.values.automatic);
        assert_eq!(s.read_settings().values, merged);
    }

    #[test]
    fn settings_apply_requires_acknowledging_new_damage_even_if_values_match() {
        let dir = tempdir().unwrap();
        let s = FieldRecording::load(Some(dir.path().to_owned()));
        let baseline = s.read_settings();
        let draft = SettingsValues {
            locale: Some(Locale::English),
            ..baseline.values
        };
        let path = dir.path().join(SETTINGS);
        let broken = r#"{"version":1,"locale":null,"automatic":null,"field":false}"#;
        fs::write(&path, broken).unwrap();
        let error = s.apply_settings(draft, json!(baseline)).unwrap_err();
        assert_eq!(serde_json::to_value(error).unwrap(), "conflict");
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        let latest = s.read_settings();
        assert_eq!(latest.values, baseline.values);
        assert_eq!(latest.invalid, ["automatic"]);
        assert_eq!(s.automatic(), Err(SettingError::Invalid));
        let repaired = s.apply_settings(draft, json!(latest)).unwrap();
        assert!(repaired.invalid.is_empty());
        assert_eq!(s.read_settings().values, draft);
    }

    #[test]
    fn settings_apply_is_atomic() {
        let dir = tempdir().unwrap();
        let load = || FieldRecording::load(Some(dir.path().to_owned()));
        let s = load();
        let old = SettingsValues {
            desktop: Desktop::default(),
            locale: None,
            automatic: true,
            field: false,
        };
        let new = SettingsValues {
            desktop: Desktop::default(),
            locale: Some(Locale::English),
            automatic: false,
            field: true,
        };
        let baseline = s.apply_settings(old, json!(s.read_settings())).unwrap();
        let before = s.snapshot();
        let error = s
            .update(
                Change::All {
                    values: new,
                    baseline: json!(baseline),
                },
                |tmp, path| {
                    assert_eq!(load().read_settings().values, old);
                    // Fail the actual replacement without damaging the previous target.
                    persist(tmp, path.parent().unwrap())
                },
            )
            .unwrap_err();
        assert_eq!(error, SettingError::WriteFailed);
        assert!(s.snapshot() == before);
        assert_eq!(load().read_settings().values, old);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

        std::thread::scope(|scope| {
            let (paused, ready) = std::sync::mpsc::channel();
            let (resume, wait) = std::sync::mpsc::channel();
            let settings = &s;
            let writer = scope.spawn(move || {
                settings.update(
                    Change::All {
                        values: new,
                        baseline: json!(baseline),
                    },
                    |tmp, path| {
                        paused.send(()).unwrap();
                        wait.recv_timeout(std::time::Duration::from_secs(5))
                            .unwrap();
                        persist(tmp, path)?;
                        assert_eq!(load().read_settings().values, new);
                        Ok(())
                    },
                )
            });
            ready.recv().unwrap();
            assert!(matches!(
                s.writer.try_lock(),
                Err(std::sync::TryLockError::WouldBlock)
            ));
            assert!(s.snapshot() == before);
            assert_eq!(load().read_settings().values, old);
            let single = scope.spawn(|| s.set_automatic(true));
            resume.send(()).unwrap();
            assert_eq!(writer.join().unwrap().unwrap().values, new);
            single.join().unwrap().unwrap();
        });
        assert_eq!(s.automatic(), Ok(true));
        assert_eq!(s.enabled(), Ok(true));
        assert_eq!(
            load().read_settings().values,
            SettingsValues {
                automatic: true,
                ..new
            }
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn settings_apply_contract_and_legacy_repairs() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let legacy = dir.path().join(MASTER);
        fs::write(&legacy, "false").unwrap();
        let s = FieldRecording::load(Some(dir.path().to_owned()));
        let input =
            json!({"locale":"zh-TW","automatic":true,"field":true,"desktop":Desktop::default()});
        let values = SettingsValues::try_from(input.clone()).unwrap();
        for incomplete in [
            json!(null),
            json!({"values":s.read_settings().values, "invalid":[]}),
        ] {
            assert_eq!(
                s.apply_settings(values, incomplete).unwrap_err(),
                SettingError::Conflict
            );
            assert!(!path.exists());
        }
        let result = s.apply_settings(values, json!(s.read_settings())).unwrap();
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            json!({"values":input,"invalid":[],"blocked":null})
        );
        assert_eq!(fs::read_to_string(legacy).unwrap(), "false");
        let before = s.snapshot();
        s.apply_settings(
            SettingsValues {
                locale: None,
                ..values
            },
            json!(s.read_settings()),
        )
        .unwrap();
        assert!(s.snapshot() == before);
        s.set(false).unwrap();
        assert_eq!(
            s.read_settings().values,
            SettingsValues {
                locale: None,
                field: false,
                ..values
            }
        );
        for bad in [
            json!(["en", true, false]),
            json!({"locale":{"ja":null},"automatic":true,"field":true}),
            json!({"locale":"other","automatic":true,"field":true}),
            json!({"automatic":true,"field":true}),
            json!({"locale":null,"automatic":true}),
            json!({"locale":null,"automatic":"yes","field":true}),
        ] {
            assert_eq!(SettingsValues::try_from(bad), Err(SettingError::Invalid));
        }
        let broken = r#"{"version":1,"locale":"ja","automatic":null,"field":true}"#;
        fs::write(&path, broken).unwrap();
        assert_eq!(s.set(false), Err(SettingError::Invalid));
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        s.set_automatic(false).unwrap();
        assert_eq!(
            s.read_settings().values,
            SettingsValues {
                locale: Some(Locale::Japanese),
                automatic: false,
                field: true,
                desktop: Desktop::default()
            }
        );
        fs::write(&path, "{").unwrap();
        assert_eq!(s.set_automatic(true), Err(SettingError::Invalid));
        s.apply_settings(values, json!(s.read_settings())).unwrap();
        assert_eq!(s.read_settings().values, values);
        let baseline = s.read_settings();
        let newer = r#"{"version":3}"#;
        fs::write(&path, newer).unwrap();
        assert_eq!(s.set(true), Err(SettingError::UnsupportedVersion));
        assert_eq!(
            s.apply_settings(values, json!(baseline)).unwrap_err(),
            SettingError::UnsupportedVersion
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), newer);
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_eq!(
            s.apply_settings(values, json!(baseline)).unwrap_err(),
            SettingError::ReadFailed
        );
        assert_eq!(s.automatic(), Ok(true));
    }
}

#[cfg(test)]
mod desktop_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn desktop_v1_upgrade_is_explicit_and_preserves_single_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS);
        let old = r#"{"version":1,"locale":"en","automatic":true,"field":false}"#;
        fs::write(&path, old).unwrap();
        let s = FieldRecording::load(Some(dir.path().to_owned()));
        let baseline = s.read_settings();
        let mut draft = json!(baseline.values);
        assert_eq!(draft["desktop"]["tray"], false);
        assert_eq!(draft["desktop"]["overlay"], false);
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        draft["desktop"]["tray"] = json!(true);
        s.apply_settings(
            SettingsValues::try_from(draft.clone()).unwrap(),
            json!(baseline),
        )
        .unwrap();
        s.set(true).unwrap();
        let file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(file["version"], 2);
        assert_eq!(file["desktop"], draft["desktop"]);
        draft["desktop"]["quiet"] = json!(true);
        draft["desktop"]["end"] = json!(1320);
        assert_eq!(
            SettingsValues::try_from(draft.clone()),
            Err(SettingError::Invalid)
        );
        draft["desktop"]["end"] = json!(1440);
        draft["version"] = json!(2);
        fs::write(&path, draft.to_string()).unwrap();
        assert_eq!(s.read_settings().invalid, ["desktop"]);
        assert_eq!(s.set(true), Err(SettingError::Invalid));
    }
}
