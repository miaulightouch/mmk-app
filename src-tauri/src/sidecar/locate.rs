use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// File name of the core executable beside the app.
const CORE_EXE: &str = "mmk-core.exe";

/// Finds the core: a non-empty override must name an existing file (no
/// fallback otherwise); with no override, `mmk-core.exe` beside the app.
pub fn core_path(env_override: Option<OsString>, exe_dir: &Path) -> Option<PathBuf> {
    let candidate = match env_override.filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => exe_dir.join(CORE_EXE),
    };
    candidate.is_file().then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn override_to_existing_file_wins() {
        let dir = tempfile::tempdir().unwrap();
        let custom = dir.path().join("custom.exe");
        fs::write(&custom, b"").unwrap();
        fs::write(dir.path().join("mmk-core.exe"), b"").unwrap();
        assert_eq!(
            core_path(Some(custom.clone().into_os_string()), dir.path()),
            Some(custom)
        );
    }

    #[test]
    fn override_to_missing_file_does_not_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("mmk-core.exe"), b"").unwrap();
        let missing = dir.path().join("missing.exe");
        assert_eq!(core_path(Some(missing.into_os_string()), dir.path()), None);
    }

    #[test]
    fn empty_override_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let beside = dir.path().join("mmk-core.exe");
        fs::write(&beside, b"").unwrap();
        assert_eq!(core_path(Some(OsString::new()), dir.path()), Some(beside));
    }

    #[test]
    fn falls_back_to_exe_dir() {
        let dir = tempfile::tempdir().unwrap();
        let beside = dir.path().join("mmk-core.exe");
        fs::write(&beside, b"").unwrap();
        assert_eq!(core_path(None, dir.path()), Some(beside));
    }

    #[test]
    fn nothing_found_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(core_path(None, dir.path()), None);
    }
}
