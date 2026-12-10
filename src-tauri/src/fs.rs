//! Writing files whole, and keeping those that cannot be read.

use std::path::Path;

/// Write `data` to `path` through a temporary file beside it, so a write cut short leaves the file as it was and it
/// is never seen half written. The temporary file's name is new each time (`.<name>.<random>.tmp`), so two writers of
/// the same file (a setting saved from the window and from a viewer at once) never write into one temporary file:
/// the last to finish is what is kept, whole. Its content is flushed to the disk before it takes the file's place,
/// so a power cut right after does not leave an empty file in its place.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = match path.parent().filter(|d| !d.as_os_str().is_empty()) {
        Some(d) => d,
        None => Path::new("."),
    };
    // A service's folder (src/region.rs) is made by the first thing kept in it.
    std::fs::create_dir_all(dir)?;
    let mut prefix = std::ffi::OsString::from(".");
    prefix.push(path.file_name().unwrap_or_default());
    prefix.push(".");
    let mut tmp = tempfile::Builder::new()
        .prefix(&prefix)
        .suffix(".tmp")
        .tempfile_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    // Closed before the move, and moved with std's rename rather than tempfile's persist: on Windows both start with
    // MoveFileEx, which is refused (access denied) while the file is open elsewhere, e.g. read by another thread or
    // being replaced by another writer; std's rename then replaces it with POSIX semantics (FileRenameInfoEx), which
    // open handles that allow deletion do not stop. Kept first: on Windows it was made with the temporary attribute,
    // which would go with it (tempfile's persist clears it the same way).
    let tmp = tmp.into_temp_path().keep().map_err(|e| e.error)?;
    std::fs::rename(&tmp, path).inspect_err(|_| remove("write", &tmp, false))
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

/// One file's writes, each told how it went, without a lock held while the disk is written (E21): a write hands in
/// its content numbered by [`Writer::ticket`] (taken where the content was taken, so the numbers follow the content's
/// order), and the content with the highest number is the one left on disk. One caller at a time writes, the latest
/// content handed in; the others wait for a write of their content or a later one, and get how that write went.
pub struct Writer {
    path: std::path::PathBuf,
    tickets: std::sync::atomic::AtomicU64,
    state: parking_lot::Mutex<WriterState>,
    done: parking_lot::Condvar,
}

struct WriterState {
    /// The latest content handed in and not written yet.
    waiting: Option<(u64, Vec<u8>)>,
    /// The highest number handed in: waiting, being written, or written. Content numbered at or below it is not
    /// taken (the number being written is not in `written` until its write ends, so that alone let an older content
    /// in behind it, to be written over it).
    newest: u64,
    /// A caller is writing.
    writing: bool,
    /// The number of the last content written (or failed to be).
    written: u64,
    /// How that write went.
    last: Result<(), (std::io::ErrorKind, String)>,
}

impl Writer {
    pub fn new(path: std::path::PathBuf) -> Self {
        Self {
            path,
            tickets: std::sync::atomic::AtomicU64::new(0),
            state: parking_lot::Mutex::new(WriterState {
                waiting: None,
                newest: 0,
                writing: false,
                written: 0,
                last: Ok(()),
            }),
            done: parking_lot::Condvar::new(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The next content's number: take it with the content (under the lock that guards what is serialized).
    pub fn ticket(&self) -> u64 {
        self.tickets
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1
    }

    /// Write `data`, numbered `n`, unless a later content is written first; returns how the write that left `data`
    /// or a later content on disk went.
    pub fn write(&self, n: u64, data: Vec<u8>) -> std::io::Result<()> {
        let mut s = self.state.lock();
        if n > s.newest {
            s.newest = n;
            s.waiting = Some((n, data));
        }
        if s.writing {
            while s.written < n {
                self.done.wait(&mut s);
            }
        } else {
            s.writing = true;
            while let Some((m, b)) = s.waiting.take() {
                let r = parking_lot::MutexGuard::unlocked(&mut s, || write_atomic(&self.path, &b));
                s.written = m;
                s.last = r.map_err(|e| (e.kind(), e.to_string()));
                self.done.notify_all();
            }
            s.writing = false;
        }
        s.last
            .clone()
            .map_err(|(kind, text)| std::io::Error::new(kind, text))
    }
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
    fn of_writes_at_once_the_content_taken_last_is_left_and_each_is_told_how_it_went() {
        let dir = tempfile::tempdir().unwrap();
        let w = std::sync::Arc::new(super::Writer::new(dir.path().join("a.json")));
        // Tickets taken in one order, writes handed in in another.
        let tickets: Vec<u64> = (0..64).map(|_| w.ticket()).collect();
        let threads: Vec<_> = tickets
            .iter()
            .rev()
            .map(|&n| {
                let w = w.clone();
                std::thread::spawn(move || w.write(n, n.to_string().into_bytes()))
            })
            .collect();
        for t in threads {
            t.join().unwrap().unwrap();
        }
        assert_eq!(std::fs::read_to_string(w.path()).unwrap(), "64");
        // One taken before the last written: nothing written, told how the later write went.
        w.write(3, b"3".to_vec()).unwrap();
        assert_eq!(std::fs::read_to_string(w.path()).unwrap(), "64");
    }

    #[test]
    fn a_write_that_fails_says_so_and_a_later_one_still_writes() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("not-a-folder");
        std::fs::write(&blocker, b"").unwrap();
        let w = super::Writer::new(blocker.join("a.json"));
        let n = w.ticket();
        assert!(w.write(n, b"1".to_vec()).is_err());
        std::fs::remove_file(&blocker).unwrap();
        let n = w.ticket();
        w.write(n, b"2".to_vec()).unwrap();
        assert_eq!(std::fs::read(w.path()).unwrap(), b"2");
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

    /// Writers of one file at once: each write lands whole (never a mix, never an error from a temporary file another
    /// writer moved away), and no temporary file is left. With one fixed temporary name (`a.json.tmp`, as before)
    /// writers write into the same file and rename it from under each other.
    #[test]
    fn writers_of_one_file_at_once_each_land_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        let bodies: Vec<Vec<u8>> = (0..8u8).map(|i| vec![b'a' + i; 64 * 1024]).collect();
        std::thread::scope(|s| {
            for body in &bodies {
                let path = &path;
                s.spawn(move || {
                    for _ in 0..50 {
                        super::write_atomic(path, body).unwrap();
                        let now = std::fs::read(path).unwrap();
                        assert!(bodies_contains(&now), "a mixed file was read");
                    }
                });
            }
        });
        fn bodies_contains(b: &[u8]) -> bool {
            b.len() == 64 * 1024 && b.iter().all(|&c| c == b[0])
        }
        assert!(bodies_contains(&std::fs::read(&path).unwrap()));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
