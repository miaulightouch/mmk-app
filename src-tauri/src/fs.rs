//! Writing files whole, and keeping those that cannot be read.

use std::path::Path;

/// Write `data` to `path` through a temporary file beside it (`<name>.tmp`), so a write cut short leaves the file
/// as it was and it is never seen half written.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    // A service's folder (src/region.rs) is made by the first thing kept in it.
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// Keep a file that could not be read beside it as `<name>.bad` (in place of an earlier one), so what is written next
/// does not take its place unseen; both the reason and the outcome are logged (`what` says whose file it is).
pub fn set_aside(path: &Path, what: &str, why: &dyn std::fmt::Display) {
    let mut bad = path.as_os_str().to_owned();
    bad.push(".bad");
    match std::fs::rename(path, &bad) {
        Ok(()) => crate::log::warn(format_args!(
            "{what}: {}: {why}; set aside as .bad",
            path.display()
        )),
        Err(e) => crate::log::warn(format_args!(
            "{what}: {}: {why}; could not be set aside: {e}",
            path.display()
        )),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_file_set_aside_keeps_its_bytes_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        std::fs::write(&path, b"{").unwrap();
        super::set_aside(&path, "test", &"unreadable");
        assert!(!path.exists());
        assert_eq!(std::fs::read(dir.path().join("a.json.bad")).unwrap(), b"{");
    }

    #[test]
    fn a_file_is_replaced_whole_and_no_temporary_one_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        super::write_atomic(&path, b"one").unwrap();
        super::write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
