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

/// `r`'s value; its error, if any, logged with `path` (`what` says whose file it is). For a write whose failure the
/// caller goes on without, which must still not go unseen.
pub fn logged<T>(what: &str, path: &Path, r: std::io::Result<T>) -> Option<T> {
    r.map_err(|e| crate::log::warn(format_args!("{what}: {}: {e}", path.display())))
        .ok()
}

/// `r`'s value, `None` when what it was about is not there; any other failure is logged as [`logged`] does: an
/// unreadable file is not taken for a missing one unseen.
pub fn found<T>(what: &str, path: &Path, r: std::io::Result<T>) -> Option<T> {
    match r {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        r => logged(what, path, r),
    }
}

/// The bytes of the file at `path`, if it can be read (see [`found`]; `what` says whose file it is).
pub fn read(what: &str, path: &Path) -> Option<Vec<u8>> {
    found(what, path, std::fs::read(path))
}

/// The entries of the folder `dir`, if it can be listed (see [`found`]).
pub fn read_dir(what: &str, dir: &Path) -> Option<std::fs::ReadDir> {
    found(what, dir, std::fs::read_dir(dir))
}

/// When the file at `path` was last written, if that can be read (see [`found`]).
pub fn modified(what: &str, path: &Path) -> Option<std::time::SystemTime> {
    found(
        what,
        path,
        std::fs::metadata(path).and_then(|m| m.modified()),
    )
}

/// Remove the file (or the empty folder: `dir`) at `path`, a failure logged as [`logged`] does, but one that is
/// already gone is not a failure: something left behind is told, nothing else.
pub fn remove(what: &str, path: &Path, dir: bool) {
    let r = if dir {
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    };
    found(what, path, r);
}

/// What reading a file MMK keeps found.
#[derive(Debug, PartialEq)]
pub enum Kept<T> {
    Read(T),
    /// No file: nothing kept yet.
    Missing,
    /// Its content did not read (damaged, or of another build); moved aside here, if it could be. Logged.
    SetAside(Option<std::path::PathBuf>),
    /// It is there but could not be opened: left as it is, and not to be written over. Logged.
    Unreadable,
}

impl<T> Kept<T> {
    /// Whether what is kept may be written in its place.
    pub fn writable(&self) -> bool {
        !matches!(self, Kept::Unreadable)
    }

    /// What it holds; `T`'s default when nothing was read.
    pub fn or_default(self) -> T
    where
        T: Default,
    {
        match self {
            Kept::Read(v) => v,
            _ => T::default(),
        }
    }

    /// What it holds, if it was read.
    pub fn read(self) -> Option<T> {
        match self {
            Kept::Read(v) => Some(v),
            _ => None,
        }
    }
}

/// Read a file MMK keeps and make it a `T` with `parse` (`what` names it in the log). A file whose content does not
/// parse is set aside as `<name>.bad` ([`set_aside`]) so nothing is written over it unseen; one that cannot be opened
/// is left as it is ([`Kept::Unreadable`]: the caller does not write it). Both are logged.
pub fn load_with<T, E: std::fmt::Display>(
    what: &str,
    path: &Path,
    parse: impl FnOnce(&[u8]) -> Result<T, E>,
) -> Kept<T> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Kept::Missing,
        Err(e) => {
            crate::log::warn(format_args!(
                "{what}: {}: {e}; left as it is and not written over",
                path.display()
            ));
            return Kept::Unreadable;
        }
    };
    match parse(&bytes) {
        Ok(v) => Kept::Read(v),
        Err(e) => Kept::SetAside(set_aside(path, what, &e)),
    }
}

/// A JSON file MMK keeps, as [`load_with`] reads it.
pub fn load_json<T: serde::de::DeserializeOwned>(what: &str, path: &Path) -> Kept<T> {
    load_with(what, path, |b| serde_json::from_slice(b))
}

/// A file written in the background ([`write_latest`]): the copy waiting to be written, and whether a writer runs.
pub type Pending = std::sync::Arc<parking_lot::Mutex<(Option<Vec<u8>>, bool)>>;

/// Write `data` to `path` in the background, so the caller neither waits for a disk nor holds its own lock while
/// writing: one writer at a time, which writes the latest copy handed in last (copies in between may be skipped).
/// A failure is logged (`what` says whose file it is).
pub fn write_latest(pending: &Pending, path: &Path, data: Vec<u8>, what: &'static str) {
    let mut w = pending.lock();
    w.0 = Some(data);
    if w.1 {
        return;
    }
    w.1 = true;
    drop(w);
    let (pending, path) = (pending.clone(), path.to_path_buf());
    std::thread::spawn(move || {
        loop {
            let Some(b) = ({
                let mut w = pending.lock();
                let b = w.0.take();
                w.1 = b.is_some();
                b
            }) else {
                return;
            };
            if let Err(e) = write_atomic(&path, &b) {
                crate::log::warn(format_args!(
                    "{what}: could not keep {}: {e}",
                    path.display()
                ));
            }
        }
    });
}

/// `path` if nothing is there, else the first of `path.2`, `path.3` … that is free: a name that takes no file's place.
pub fn unused(path: &Path) -> Option<std::path::PathBuf> {
    (1..10_000u32)
        .map(|n| {
            let mut p = path.as_os_str().to_owned();
            if n > 1 {
                p.push(format!(".{n}"));
            }
            std::path::PathBuf::from(p)
        })
        .find(|p| !p.exists())
}

/// Keep a file whose content could not be read beside it as `<name>.bad` (`<name>.bad.2`, `.3` … when one is there
/// already: none is replaced), so what is written next does not take its place unseen; both the reason and the
/// outcome are logged (`what` says whose file it is). Returns where it went, if it was moved.
pub fn set_aside(
    path: &Path,
    what: &str,
    why: &dyn std::fmt::Display,
) -> Option<std::path::PathBuf> {
    let mut bad = path.as_os_str().to_owned();
    bad.push(".bad");
    let Some(bad) = unused(Path::new(&bad)) else {
        crate::log::warn(format_args!(
            "{what}: {}: {why}; not set aside: too many kept already",
            path.display()
        ));
        return None;
    };
    match std::fs::rename(path, &bad) {
        Ok(()) => {
            crate::log::warn(format_args!(
                "{what}: {}: {why}; set aside as {}",
                path.display(),
                bad.display()
            ));
            Some(bad)
        }
        Err(e) => {
            crate::log::warn(format_args!(
                "{what}: {}: {why}; could not be set aside: {e}",
                path.display()
            ));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn logged_gives_the_value_or_none_on_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x");
        assert_eq!(
            super::logged("test", &p, std::fs::write(&p, b"a")),
            Some(())
        );
        let missing = dir.path().join("no/such/folder/x");
        assert_eq!(
            super::logged("test", &missing, std::fs::write(&missing, b"a")),
            None
        );
    }

    #[test]
    fn read_tells_missing_from_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.json");
        assert_eq!(super::read("test", &p), None, "not there");
        // A folder where a file is wanted cannot be read: None too (and logged).
        assert_eq!(super::read("test", dir.path()), None);
        std::fs::write(&p, b"[1,2]").unwrap();
        assert_eq!(super::read("test", &p), Some(b"[1,2]".to_vec()));
        assert!(super::read_dir("test", dir.path()).is_some());
        assert!(super::read_dir("test", &dir.path().join("none")).is_none());
    }

    #[test]
    fn remove_takes_a_file_or_an_empty_folder_and_a_gone_one_is_no_failure() {
        let dir = tempfile::tempdir().unwrap();
        let (f, d) = (dir.path().join("f"), dir.path().join("d"));
        std::fs::write(&f, b"a").unwrap();
        std::fs::create_dir(&d).unwrap();
        super::remove("test", &f, false);
        super::remove("test", &d, true);
        assert!(!f.exists() && !d.exists());
        super::remove("test", &f, false); // already gone: nothing happens
        // A folder that is not empty stays (the failure is logged).
        std::fs::create_dir(&d).unwrap();
        std::fs::write(d.join("in"), b"a").unwrap();
        super::remove("test", &d, true);
        assert!(d.join("in").exists());
    }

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
    fn a_second_file_set_aside_keeps_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        std::fs::write(&path, b"1").unwrap();
        super::set_aside(&path, "test", &"unreadable");
        std::fs::write(&path, b"2").unwrap();
        super::set_aside(&path, "test", &"unreadable");
        assert_eq!(std::fs::read(dir.path().join("a.json.bad")).unwrap(), b"1");
        assert_eq!(
            std::fs::read(dir.path().join("a.json.bad.2")).unwrap(),
            b"2"
        );
    }

    #[test]
    fn a_json_file_reads_or_is_set_aside() {
        use super::Kept;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        assert_eq!(super::load_json::<Vec<u32>>("test", &path), Kept::Missing);
        std::fs::write(&path, b"[1,2]").unwrap();
        assert_eq!(
            super::load_json::<Vec<u32>>("test", &path),
            Kept::Read(vec![1, 2])
        );
        // Of another shape (a field gone, renamed or retyped): kept aside, not read as empty.
        std::fs::write(&path, b"{\"a\":1}").unwrap();
        let bad = dir.path().join("a.json.bad");
        assert_eq!(
            super::load_json::<Vec<u32>>("test", &path),
            Kept::SetAside(Some(bad.clone()))
        );
        assert!(!path.exists());
        assert_eq!(std::fs::read(&bad).unwrap(), b"{\"a\":1}");
        // A folder where the file should be: cannot be read, left as it is.
        std::fs::create_dir(&path).unwrap();
        let k = super::load_json::<Vec<u32>>("test", &path);
        assert_eq!(k, Kept::Unreadable);
        assert!(!k.writable());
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
