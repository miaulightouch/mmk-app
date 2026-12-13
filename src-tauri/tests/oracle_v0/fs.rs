//! Writing files whole, and keeping those that cannot be read.

use std::path::Path;

/// A mutex under which no file is read or written (E21): what is kept is taken under it, and the disk is reached after
/// it is let go. Tests hold to it: in a test build each thread counts the `Lock`s it holds, and reaching the disk
/// through this module ([`write_atomic`], [`read_file`], [`read_dir`], [`modified`], [`remove`], [`Writer::write`]:
/// [`no_lock_held`]) panics while it holds one. A call made straight to `std::fs` is not counted: code that keeps
/// files under a `Lock` reaches them through this module, or calls [`no_lock_held`] itself where it cannot (the
/// `.part` files history appends to).
#[derive(Default)]
pub struct Lock<T>(parking_lot::Mutex<T>);

pub struct LockGuard<'a, T>(parking_lot::MutexGuard<'a, T>);

#[cfg(test)]
thread_local! {
    static HELD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// One more `Lock` (`by` 1) or one fewer (`by` -1) held by this thread; counted in tests only.
#[cfg_attr(not(test), allow(unused_variables))]
fn held(by: i32) {
    #[cfg(test)]
    HELD.with(|h| h.set(h.get().checked_add_signed(by).expect("Lock count")));
}

/// The disk is about to be reached for `path`: in a test, a panic if this thread holds a [`Lock`].
#[cfg_attr(not(test), allow(unused_variables))]
pub fn no_lock_held(path: &Path) {
    #[cfg(test)]
    HELD.with(|h| {
        assert!(
            h.get() == 0,
            "{}: reached with {} lock(s) held (E21)",
            path.display(),
            h.get()
        )
    });
}

impl<T> Lock<T> {
    pub const fn new(v: T) -> Self {
        Self(parking_lot::Mutex::new(v))
    }

    pub fn lock(&self) -> LockGuard<'_, T> {
        let g = self.0.lock();
        held(1);
        LockGuard(g)
    }
}

impl<T> LockGuard<'_, T> {
    /// Run `f` with the lock let go for its time (as `MutexGuard::unlocked`).
    pub fn unlocked<U>(g: &mut Self, f: impl FnOnce() -> U) -> U {
        /// Counts the lock as held again when `f` is done, also when it panics (it is taken again then too).
        struct Again;
        impl Drop for Again {
            fn drop(&mut self) {
                held(1);
            }
        }
        held(-1);
        let _again = Again;
        parking_lot::MutexGuard::unlocked(&mut g.0, f)
    }

    /// Wait on `c` (as `Condvar::wait`); the lock is let go meanwhile, and nothing else runs on this thread. In a
    /// test a wait longer than [`TEST_WAIT`] panics: a caller left waiting fails the test rather than holding it up.
    pub fn wait(g: &mut Self, c: &parking_lot::Condvar) {
        #[cfg(not(test))]
        c.wait(&mut g.0);
        #[cfg(test)]
        assert!(
            !c.wait_for(&mut g.0, TEST_WAIT).timed_out(),
            "waited {TEST_WAIT:?} under a Lock"
        );
    }
}

/// The longest a test waits under a [`Lock`].
#[cfg(test)]
const TEST_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

impl<T> Drop for LockGuard<'_, T> {
    fn drop(&mut self) {
        held(-1);
    }
}

impl<T> std::ops::Deref for LockGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> std::ops::DerefMut for LockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

/// Write `data` to `path` through a temporary file beside it, so a write cut short leaves the file as it was and it
/// is never seen half written. The temporary file's name is new each time (`.<name>.<random>.tmp`), so two writers of
/// the same file (a setting saved from the window and from a viewer at once) never write into one temporary file:
/// the last to finish is what is kept, whole. Its content is flushed to the disk before it takes the file's place,
/// so a power cut right after does not leave an empty file in its place.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    no_lock_held(path);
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
    std::fs::rename(&tmp, path).inspect_err(|_| {
        remove("write", &tmp, false);
    })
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

/// The bytes of the file at `path`. On Windows a file is refused (access denied) for the moment another writer's
/// [`write_atomic`] is putting a new one in its place; that is tried again for up to about 0.1 s, so a reader is not
/// told a file it can read is unreadable. A file still refused after that is reported as refused.
pub fn read_file(path: impl AsRef<Path>) -> std::io::Result<Vec<u8>> {
    let path = path.as_ref();
    no_lock_held(path);
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Err(e)
                if cfg!(windows)
                    && e.kind() == std::io::ErrorKind::PermissionDenied
                    && tries < 20 =>
            {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            r => return r,
        }
    }
}

/// The bytes of the file at `path`, if it can be read (see [`found`] and [`read_file`]; `what` says whose file it
/// is).
pub fn read(what: &str, path: &Path) -> Option<Vec<u8>> {
    found(what, path, read_file(path))
}

/// The entries of the folder `dir`, if it can be listed (see [`found`]).
pub fn read_dir(what: &str, dir: &Path) -> Option<std::fs::ReadDir> {
    no_lock_held(dir);
    found(what, dir, std::fs::read_dir(dir))
}

/// When the file at `path` was last written, if that can be read (see [`found`]).
pub fn modified(what: &str, path: &Path) -> Option<std::time::SystemTime> {
    no_lock_held(path);
    found(
        what,
        path,
        std::fs::metadata(path).and_then(|m| m.modified()),
    )
}

/// Remove the file (or the empty folder: `dir`) at `path`, a failure logged as [`logged`] does, but one that is
/// already gone is not a failure: something left behind is told, nothing else. Whether it is gone.
pub fn remove(what: &str, path: &Path, dir: bool) -> bool {
    no_lock_held(path);
    let r = if dir {
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    };
    match r {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        r => logged(what, path, r).is_some(),
    }
}

/// One file's writes, each told how it went, without a lock held while the disk is written (E21): a write hands in
/// its content numbered by [`Writer::ticket`] (taken where the content was taken, so the numbers follow the content's
/// order), and the content with the highest number is the one left on disk. One caller at a time writes, the latest
/// content handed in; the others wait for a write of their content or a later one, and get how that write went.
pub struct Writer {
    path: std::path::PathBuf,
    tickets: std::sync::atomic::AtomicU64,
    state: Lock<WriterState>,
    done: parking_lot::Condvar,
    /// Run just before each write reaches the disk (tests hold a write there).
    #[cfg(test)]
    before_disk: parking_lot::Mutex<Option<Box<dyn FnMut() + Send>>>,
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
            state: Lock::new(WriterState {
                waiting: None,
                newest: 0,
                writing: false,
                written: 0,
                last: Ok(()),
            }),
            done: parking_lot::Condvar::new(),
            #[cfg(test)]
            before_disk: parking_lot::Mutex::default(),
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
        // The caller may be the one that writes.
        no_lock_held(&self.path);
        let mut s = self.state.lock();
        if n > s.newest {
            s.newest = n;
            s.waiting = Some((n, data));
        }
        // Until `n` or a later content is written: written here when no caller is writing (also when the one that
        // was stopped on a panic, leaving what was handed in after), waited for otherwise.
        while s.written < n {
            if s.writing {
                LockGuard::wait(&mut s, &self.done);
                continue;
            }
            s.writing = true;
            while let Some((m, b)) = s.waiting.take() {
                let r = LockGuard::unlocked(&mut s, || {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        #[cfg(test)]
                        if let Some(f) = self.before_disk.lock().as_mut() {
                            f();
                        }
                        write_atomic(&self.path, &b)
                    }))
                });
                s.written = m;
                match r {
                    Ok(r) => s.last = r.map_err(|e| (e.kind(), e.to_string())),
                    Err(panic) => {
                        // Not left writing for good: those waiting are told the write failed, or one of them writes
                        // what was handed in after.
                        s.last = Err((
                            std::io::ErrorKind::Other,
                            "the write stopped on a panic".into(),
                        ));
                        s.writing = false;
                        self.done.notify_all();
                        drop(s);
                        std::panic::resume_unwind(panic);
                    }
                }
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
    /// Its content did not read (damaged, or of another build); moved aside here. Logged.
    SetAside(std::path::PathBuf),
    /// It is there but could not be opened, or did not read and could not be moved aside: left as it is, and not to
    /// be written over. Logged.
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

/// Kept files found not to read (set aside) or not to open since MMK started, one entry per file name, for the status
/// bar. Made once at start and handed to whatever reads kept files ([`load_with`]); most are read before any page
/// listens, so a page asks for them when it starts ([`Found::told`], the `problems` command) as well as hearing
/// those found once the app is up ([`Found::listen`]: `problem` events).
#[derive(Default)]
pub struct Found {
    told: parking_lot::Mutex<Vec<crate::web::Problem>>,
    app: std::sync::OnceLock<tauri::AppHandle>,
}

impl Found {
    /// Tell those found from now on to the app's pages as they are found.
    pub fn listen(&self, app: &tauri::AppHandle) {
        let _ = self.app.set(app.clone());
    }

    /// Those found so far.
    pub fn told(&self) -> Vec<crate::web::Problem> {
        self.told.lock().clone()
    }

    /// Keep, and tell if a page can hear it, what was found of the kept file at `path`: set aside as `aside`, or
    /// (with none) left in place, `opened` or not. Only file names go with it (web clients get it too).
    fn tell(&self, path: &Path, aside: Option<&Path>, opened: bool) {
        let name = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let file = name(path);
        let message = match aside {
            Some(a) => {
                crate::msg::Msg::with("err.kept.setAside", &[("file", &file), ("aside", &name(a))])
            }
            None if opened => crate::msg::Msg::with("err.kept.notSetAside", &[("file", &file)]),
            None => crate::msg::Msg::with("err.kept.unreadable", &[("file", &file)]),
        };
        let p = crate::web::Problem {
            r#where: format!("kept:{file}"),
            message,
        };
        {
            let mut t = self.told.lock();
            t.retain(|x| x.r#where != p.r#where);
            t.push(p.clone());
        }
        if let Some(app) = self.app.get() {
            crate::web::emit(app, "problem", p);
        }
    }
}

/// Read a file MMK keeps and make it a `T` with `parse` (`what` names it in the log). A file whose content does not
/// parse is set aside as `<name>.bad` ([`set_aside`]) so nothing is written over it unseen; one that cannot be opened
/// is left as it is ([`Kept::Unreadable`]: the caller does not write it), and so is one that did not parse and could
/// not be set aside (it would be written over in place). All are logged.
pub fn load_with<T, E: std::fmt::Display>(
    what: &str,
    path: &Path,
    found: &Found,
    parse: impl FnOnce(&[u8]) -> Result<T, E>,
) -> Kept<T> {
    let bytes = match read_file(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Kept::Missing,
        Err(e) => {
            crate::log::warn(format_args!(
                "{what}: {}: {e}; left as it is and not written over",
                path.display()
            ));
            found.tell(path, None, false);
            return Kept::Unreadable;
        }
    };
    match parse(&bytes) {
        Ok(v) => Kept::Read(v),
        Err(e) => match set_aside(path, what, &e) {
            Some(bad) => {
                found.tell(path, Some(&bad), true);
                Kept::SetAside(bad)
            }
            None => {
                found.tell(path, None, true);
                Kept::Unreadable
            }
        },
    }
}

/// A JSON file MMK keeps, as [`load_with`] reads it.
pub fn load_json<T: serde::de::DeserializeOwned>(
    what: &str,
    path: &Path,
    found: &Found,
) -> Kept<T> {
    load_with(what, path, found, |b| serde_json::from_slice(b))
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

/// For tests: take every name [`set_aside`] could move `path` to (`<name>.bad`, `.bad.2` … `.bad.9999`), so it
/// cannot set `path` aside.
#[cfg(test)]
pub fn take_every_aside_name(path: &Path) {
    for n in 1..10_000u32 {
        let mut p = path.as_os_str().to_owned();
        p.push(".bad");
        if n > 1 {
            p.push(format!(".{n}"));
        }
        std::fs::write(p, b"kept before").unwrap();
    }
    assert!(unused(Path::new(&format!("{}.bad", path.display()))).is_none());
}
