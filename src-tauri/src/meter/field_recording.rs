//! Automatic history preferences, independent of live combat snapshots.
use super::encounters::Encounter;
use serde::Serialize;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tempfile::NamedTempFile;

const MASTER: &str = "automatic-history.json";
const FILE_NAME: &str = "field-recording.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingError {
    Unavailable,
    ReadFailed,
    Invalid,
    WriteFailed,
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

pub struct FieldRecording {
    directory: Option<PathBuf>,
    writer: Mutex<()>,
    committed: Mutex<Preferences>,
}

impl FieldRecording {
    /// Keep startup independent of configuration errors. A subsequent explicit
    /// write can repair invalid data without silently resetting it on launch.
    pub fn load(directory: Option<PathBuf>) -> Self {
        let value = directory
            .as_deref()
            .ok_or(SettingError::Unavailable)
            .and_then(|dir| Self::read(dir, FILE_NAME, false));
        let automatic = directory
            .as_deref()
            .ok_or(SettingError::Unavailable)
            .and_then(|dir| Self::read(dir, MASTER, true));
        Self {
            directory,
            writer: Mutex::new(()),
            committed: Mutex::new(Preferences {
                automatic,
                field: value,
            }),
        }
    }

    fn read(directory: &Path, name: &str, default: bool) -> Result<bool, SettingError> {
        let file = match File::open(directory.join(name)) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(default),
            Err(_) => return Err(SettingError::ReadFailed),
        };
        serde_json::from_reader(file).map_err(|e| {
            if e.is_io() {
                SettingError::ReadFailed
            } else {
                SettingError::Invalid
            }
        })
    }

    // The ingest path only copies the last committed values. It never
    // acquires the writer lock held across filesystem operations.
    pub(crate) fn snapshot(&self) -> Preferences {
        self.committed.lock().map(|p| *p).unwrap_or(Preferences {
            automatic: Err(SettingError::Unavailable),
            field: Err(SettingError::Unavailable),
        })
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
        self.update(MASTER, enabled)
    }

    pub fn set(&self, enabled: bool) -> Result<(), SettingError> {
        self.update(FILE_NAME, enabled)
    }

    fn update(&self, name: &str, enabled: bool) -> Result<(), SettingError> {
        let directory = self.directory.as_deref().ok_or(SettingError::Unavailable)?;
        // Serialize writers and publish only after the same-directory replace.
        let _writer = self.writer.lock().map_err(|_| SettingError::Unavailable)?;
        Self::save(directory, name, enabled).map_err(|_| SettingError::WriteFailed)?;
        let mut committed = self
            .committed
            .lock()
            .map_err(|_| SettingError::Unavailable)?;
        if name == MASTER {
            committed.automatic = Ok(enabled);
        } else {
            committed.field = Ok(enabled);
        }
        Ok(())
    }

    fn save(directory: &Path, name: &str, enabled: bool) -> std::io::Result<()> {
        fs::create_dir_all(directory)?;
        let mut tmp = NamedTempFile::new_in(directory)?;
        writeln!(tmp, "{enabled}")?;
        tmp.as_file().sync_all()?;
        tmp.persist(directory.join(name))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::encounters::{Encounter, Kind};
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
        // Replace the target with a directory so the final replace fails.
        let path = folder.join("field-recording.json");
        let saved = folder.join("saved");
        fs::rename(&path, &saved).unwrap();
        fs::create_dir(&path).unwrap();
        let error = settings.set(false).unwrap_err();
        assert_eq!(serde_json::to_string(&error).unwrap(), r#""writeFailed""#);
        assert_eq!(settings.enabled(), Ok(true));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        assert_eq!(load().enabled(), Err(SettingError::ReadFailed));
        let unavailable = FieldRecording::load(None);
        assert_eq!(unavailable.enabled(), Err(SettingError::Unavailable));
        assert_eq!(unavailable.set(true), Err(SettingError::Unavailable));
    }
}
