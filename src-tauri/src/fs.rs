//! Whole-file writes, reads that say what failed, files that cannot be read set aside, and the locks that keep disk work
//! out from under a lock. Spec: spec/fs-log-msg.md.

use std::fmt::Display;
use std::io::{self, Write};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use parking_lot::{Condvar, Mutex};

use crate::msg::Msg;
use crate::web::Problem;

// ---------------------------------------------------------------------------
// Lock

#[cfg(test)]
thread_local! {
    static HELD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn held_up() {
    #[cfg(test)]
    HELD.with(|h| h.set(h.get() + 1));
}

fn held_down() {
    #[cfg(test)]
    HELD.with(|h| {
        let n = h.get();
        if n == 0 {
            panic!("Lock count");
        }
        h.set(n - 1);
    });
}

#[derive(Default)]
pub struct Lock<T>(parking_lot::Mutex<T>);

pub struct LockGuard<'a, T>(parking_lot::MutexGuard<'a, T>);

impl<T> Lock<T> {
    pub const fn new(v: T) -> Self {
        Lock(parking_lot::Mutex::new(v))
    }

    pub fn lock(&self) -> LockGuard<'_, T> {
        let guard = self.0.lock();
        held_up();
        LockGuard(guard)
    }
}

impl<T> LockGuard<'_, T> {
    pub fn unlocked<U>(g: &mut Self, f: impl FnOnce() -> U) -> U {
        struct Back;
        impl Drop for Back {
            fn drop(&mut self) {
                held_up();
            }
        }
        held_down();
        let _back = Back;
        parking_lot::MutexGuard::unlocked(&mut g.0, f)
    }

    pub fn wait(g: &mut Self, c: &Condvar) {
        #[cfg(not(test))]
        c.wait(&mut g.0);
        #[cfg(test)]
        if c.wait_for(&mut g.0, std::time::Duration::from_secs(30))
            .timed_out()
        {
            panic!("waited 30s under a Lock");
        }
    }
}

impl<T> Drop for LockGuard<'_, T> {
    fn drop(&mut self) {
        held_down();
    }
}

impl<T> Deref for LockGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for LockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

#[cfg_attr(not(test), allow(unused_variables))]
pub fn no_lock_held(path: &Path) {
    #[cfg(test)]
    {
        let n = HELD.with(|h| h.get());
        if n != 0 {
            panic!("{}: reached with {n} lock(s) held (E21)", path.display());
        }
    }
}

// ---------------------------------------------------------------------------
// Files

pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    no_lock_held(path);
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(dir)?;
    let mut prefix = std::ffi::OsString::from(".");
    if let Some(name) = path.file_name() {
        prefix.push(name);
    }
    prefix.push(".");
    let mut tmp = tempfile::Builder::new()
        .prefix(&prefix)
        .suffix(".tmp")
        .tempfile_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    let tmp_path = tmp.into_temp_path().keep().map_err(|e| e.error)?;
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        remove("write", &tmp_path, false);
        return Err(e);
    }
    Ok(())
}

pub fn logged<T>(what: &str, path: &Path, r: io::Result<T>) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            crate::log::warn(format_args!("{what}: {}: {e}", path.display()));
            None
        }
    }
}

pub fn found<T>(what: &str, path: &Path, r: io::Result<T>) -> Option<T> {
    match r {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        r => logged(what, path, r),
    }
}

pub fn read_file(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    no_lock_held(path);
    let mut r = std::fs::read(path);
    if cfg!(windows) {
        let mut retries = 0;
        while retries < 20 && matches!(&r, Err(e) if e.kind() == io::ErrorKind::PermissionDenied) {
            std::thread::sleep(std::time::Duration::from_millis(5));
            r = std::fs::read(path);
            retries += 1;
        }
    }
    r
}

pub fn read(what: &str, path: &Path) -> Option<Vec<u8>> {
    found(what, path, read_file(path))
}

pub fn read_dir(what: &str, dir: &Path) -> Option<std::fs::ReadDir> {
    no_lock_held(dir);
    found(what, dir, std::fs::read_dir(dir))
}

pub fn modified(what: &str, path: &Path) -> Option<SystemTime> {
    no_lock_held(path);
    found(
        what,
        path,
        std::fs::metadata(path).and_then(|m| m.modified()),
    )
}

pub fn remove(what: &str, path: &Path, dir: bool) -> bool {
    no_lock_held(path);
    let r = if dir {
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    };
    match r {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
        Err(e) => {
            crate::log::warn(format_args!("{what}: {}: {e}", path.display()));
            false
        }
    }
}

pub fn unused(path: &Path) -> Option<PathBuf> {
    (1..10_000u32)
        .map(|n| {
            if n == 1 {
                path.to_path_buf()
            } else {
                let mut name = path.as_os_str().to_owned();
                name.push(format!(".{n}"));
                PathBuf::from(name)
            }
        })
        .find(|candidate| !candidate.exists())
}

pub fn set_aside(path: &Path, what: &str, why: &dyn Display) -> Option<PathBuf> {
    let mut bad = path.as_os_str().to_owned();
    bad.push(".bad");
    let Some(target) = unused(Path::new(&bad)) else {
        crate::log::warn(format_args!(
            "{what}: {}: {why}; not set aside: too many kept already",
            path.display()
        ));
        return None;
    };
    match std::fs::rename(path, &target) {
        Ok(()) => {
            crate::log::warn(format_args!(
                "{what}: {}: {why}; set aside as {}",
                path.display(),
                target.display()
            ));
            Some(target)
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
pub fn take_every_aside_name(path: &Path) {
    let base = format!("{}.bad", path.display());
    for n in 1..10_000u32 {
        let name = if n == 1 {
            base.clone()
        } else {
            format!("{base}.{n}")
        };
        std::fs::write(&name, b"kept before").unwrap();
    }
    assert_eq!(unused(Path::new(&base)), None);
}

// ---------------------------------------------------------------------------
// Writer

struct WriterState {
    waiting: Option<(u64, Vec<u8>)>,
    newest: u64,
    writing: bool,
    written: u64,
    last: Result<(), (io::ErrorKind, String)>,
}

pub struct Writer {
    path: PathBuf,
    tickets: AtomicU64,
    state: Lock<WriterState>,
    done: Condvar,
    #[cfg(test)]
    before_disk: Mutex<Option<Box<dyn FnMut() + Send>>>,
}

impl Writer {
    pub fn new(path: PathBuf) -> Self {
        Writer {
            path,
            tickets: AtomicU64::new(0),
            state: Lock::new(WriterState {
                waiting: None,
                newest: 0,
                writing: false,
                written: 0,
                last: Ok(()),
            }),
            done: Condvar::new(),
            #[cfg(test)]
            before_disk: Mutex::new(None),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn ticket(&self) -> u64 {
        self.tickets.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn write(&self, n: u64, data: Vec<u8>) -> io::Result<()> {
        no_lock_held(&self.path);
        let mut s = self.state.lock();
        if n > s.newest {
            s.newest = n;
            s.waiting = Some((n, data));
        } else {
            drop(data);
        }
        while s.written < n {
            if s.writing {
                LockGuard::wait(&mut s, &self.done);
                continue;
            }
            s.writing = true;
            while let Some((m, bytes)) = s.waiting.take() {
                let outcome = LockGuard::unlocked(&mut s, || {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        #[cfg(test)]
                        if let Some(hook) = self.before_disk.lock().as_mut() {
                            hook();
                        }
                        write_atomic(&self.path, &bytes)
                    }))
                });
                s.written = m;
                match outcome {
                    Ok(r) => {
                        s.last = r.map_err(|e| (e.kind(), e.to_string()));
                        self.done.notify_all();
                    }
                    Err(panic) => {
                        s.last = Err((
                            io::ErrorKind::Other,
                            "the write stopped on a panic".to_string(),
                        ));
                        s.writing = false;
                        self.done.notify_all();
                        drop(s);
                        std::panic::resume_unwind(panic);
                    }
                }
            }
            s.writing = false;
        }
        match &s.last {
            Ok(()) => Ok(()),
            Err((kind, text)) => Err(io::Error::new(*kind, text.clone())),
        }
    }
}

// ---------------------------------------------------------------------------
// Kept, Found, load

#[derive(Debug, PartialEq)]
pub enum Kept<T> {
    Read(T),
    Missing,
    SetAside(PathBuf),
    Unreadable,
}

impl<T> Kept<T> {
    pub fn writable(&self) -> bool {
        !matches!(self, Kept::Unreadable)
    }

    pub fn or_default(self) -> T
    where
        T: Default,
    {
        match self {
            Kept::Read(v) => v,
            _ => T::default(),
        }
    }

    pub fn read(self) -> Option<T> {
        match self {
            Kept::Read(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Found {
    told: Mutex<Vec<Problem>>,
    app: OnceLock<tauri::AppHandle>,
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Found {
    pub fn listen(&self, app: &tauri::AppHandle) {
        let _ = self.app.set(app.clone());
    }

    pub fn told(&self) -> Vec<Problem> {
        self.told.lock().clone()
    }

    fn tell(&self, path: &Path, aside: Option<&Path>, opened: bool) {
        let file = file_name(path);
        let message = match aside {
            Some(a) => {
                let aside = file_name(a);
                Msg::with("err.kept.setAside", &[("file", &file), ("aside", &aside)])
            }
            None if opened => Msg::with("err.kept.notSetAside", &[("file", &file)]),
            None => Msg::with("err.kept.unreadable", &[("file", &file)]),
        };
        let problem = Problem {
            r#where: format!("kept:{file}"),
            message,
        };
        {
            let mut told = self.told.lock();
            told.retain(|p| p.r#where != problem.r#where);
            told.push(problem.clone());
        }
        if let Some(app) = self.app.get() {
            crate::web::emit(app, "problem", problem);
        }
    }
}

pub fn load_with<T, E: Display>(
    what: &str,
    path: &Path,
    found: &Found,
    parse: impl FnOnce(&[u8]) -> Result<T, E>,
) -> Kept<T> {
    let bytes = match read_file(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Kept::Missing,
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

pub fn load_json<T: serde::de::DeserializeOwned>(
    what: &str,
    path: &Path,
    found: &Found,
) -> Kept<T> {
    load_with(what, path, found, |b| serde_json::from_slice(b))
}

// ---------------------------------------------------------------------------
// write_latest

pub type Pending = Arc<Mutex<(Option<Vec<u8>>, bool)>>;

fn next_pending(pending: &Pending) -> Option<Vec<u8>> {
    let mut p = pending.lock();
    let next = p.0.take();
    p.1 = next.is_some();
    next
}

pub fn write_latest(pending: &Pending, path: &Path, data: Vec<u8>, what: &'static str) {
    {
        let mut p = pending.lock();
        p.0 = Some(data);
        if p.1 {
            return;
        }
        p.1 = true;
    }
    let pending = Arc::clone(pending);
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        while let Some(bytes) = next_pending(&pending) {
            if let Err(e) = write_atomic(&path, &bytes) {
                crate::log::warn(format_args!(
                    "{what}: could not keep {}: {e}",
                    path.display()
                ));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn entries(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn panics<R>(f: impl FnOnce() -> R) -> bool {
        catch_unwind(AssertUnwindSafe(f)).is_err()
    }

    #[test]
    fn logged_gives_the_value_or_none_on_an_error() {
        let d = dir();
        assert_eq!(logged("t", d.path(), Ok(())), Some(()));
        let p = d.path().join("no/such/folder/x");
        let r = std::fs::write(&p, b"x");
        assert_eq!(logged("write", &p, r), None);
        let lines = crate::log::take_logged();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("WARN write: "), "{lines:?}");
        assert!(found("t", &p, Err::<(), _>(io::ErrorKind::NotFound.into())).is_none());
        assert!(crate::log::take_logged().is_empty());
    }

    #[test]
    fn read_tells_missing_from_unreadable() {
        let d = dir();
        assert_eq!(read("t", &d.path().join("missing")), None);
        assert!(crate::log::take_logged().is_empty());
        assert_eq!(read("t", d.path()), None);
        assert_eq!(crate::log::take_logged().len(), 1);
        let f = d.path().join("f");
        std::fs::write(&f, [1, 2]).unwrap();
        assert_eq!(read("t", &f), Some(vec![1, 2]));
        assert!(read_dir("t", d.path()).is_some());
        assert!(read_dir("t", &d.path().join("missing")).is_none());
        assert!(modified("t", &f).is_some());
        assert!(modified("t", &d.path().join("missing")).is_none());
    }

    #[test]
    fn remove_takes_a_file_or_an_empty_folder_and_a_gone_one_is_no_failure() {
        let d = dir();
        let f = d.path().join("f");
        std::fs::write(&f, b"x").unwrap();
        assert!(remove("t", &f, false));
        assert!(!f.exists());
        let e = d.path().join("e");
        std::fs::create_dir(&e).unwrap();
        assert!(remove("t", &e, true));
        assert!(!e.exists());
        assert!(remove("t", &e, true));
        assert!(remove("t", &f, false));
        let full = d.path().join("full");
        std::fs::create_dir(&full).unwrap();
        std::fs::write(full.join("x"), b"x").unwrap();
        assert!(!remove("t", &full, true));
        assert!(full.join("x").exists());
    }

    #[test]
    fn of_writes_at_once_only_the_newest_lands_and_all_return_ok() {
        let d = dir();
        let w = Arc::new(Writer::new(d.path().join("w")));
        let tickets: Vec<u64> = (0..64).map(|_| w.ticket()).collect();
        assert_eq!(tickets[0], 1);
        let handles: Vec<_> = tickets
            .iter()
            .rev()
            .map(|&n| {
                let w = Arc::clone(&w);
                std::thread::spawn(move || w.write(n, n.to_string().into_bytes()))
            })
            .collect();
        for h in handles {
            h.join().unwrap().unwrap();
        }
        assert_eq!(std::fs::read(w.path()).unwrap(), b"64");
        w.write(3, b"3".to_vec()).unwrap();
        assert_eq!(std::fs::read(w.path()).unwrap(), b"64");
    }

    #[test]
    fn one_handed_in_during_a_write_returns_once_it_is_written() {
        let d = dir();
        let w = Arc::new(Writer::new(d.path().join("w")));
        let (entered_tx, entered_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        *w.before_disk.lock() = Some(Box::new(move || {
            let _ = entered_tx.send(());
            let _ = release_rx.recv();
        }));
        let t1 = w.ticket();
        let t2 = w.ticket();
        let first = {
            let w = Arc::clone(&w);
            std::thread::spawn(move || w.write(t1, b"1".to_vec()))
        };
        entered_rx.recv().unwrap();
        let (done_tx, done_rx) = mpsc::channel();
        let second = {
            let w = Arc::clone(&w);
            std::thread::spawn(move || {
                let r = w.write(t2, b"2".to_vec());
                done_tx.send(()).unwrap();
                r
            })
        };
        assert!(done_rx.recv_timeout(Duration::from_millis(300)).is_err());
        release_tx.send(()).unwrap();
        drop(release_tx);
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();
        assert_eq!(std::fs::read(w.path()).unwrap(), b"2");
    }

    #[test]
    fn a_write_stopped_on_a_panic_lets_the_waiting_ones_go_on() {
        let d = dir();
        let w = Arc::new(Writer::new(d.path().join("w")));
        let (entered_tx, entered_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let mut panicked = false;
        *w.before_disk.lock() = Some(Box::new(move || {
            let _ = entered_tx.send(());
            let _ = release_rx.recv();
            if !std::mem::replace(&mut panicked, true) {
                panic!("disk on fire");
            }
        }));
        let (t1, t2, t3) = (w.ticket(), w.ticket(), w.ticket());
        let first = {
            let w = Arc::clone(&w);
            std::thread::spawn(move || w.write(t1, b"1".to_vec()))
        };
        entered_rx.recv().unwrap();
        let wait_for_newest = |n: u64| {
            let start = Instant::now();
            while w.state.lock().newest < n {
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let second = {
            let w = Arc::clone(&w);
            std::thread::spawn(move || w.write(t2, b"2".to_vec()))
        };
        wait_for_newest(t2);
        let third = {
            let w = Arc::clone(&w);
            std::thread::spawn(move || w.write(t3, b"3".to_vec()))
        };
        wait_for_newest(t3);
        std::thread::sleep(Duration::from_millis(50));
        release_tx.send(()).unwrap();
        drop(release_tx);
        assert!(first.join().is_err());
        second.join().unwrap().unwrap();
        third.join().unwrap().unwrap();
        assert_eq!(std::fs::read(w.path()).unwrap(), b"3");

        // The same ticket asked again during a panicking write gets the failure.
        let (entered_tx, entered_rx) = mpsc::channel::<()>();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        *w.before_disk.lock() = Some(Box::new(move || {
            let _ = entered_tx.send(());
            let _ = release_rx.recv();
            panic!("disk on fire again");
        }));
        let t4 = w.ticket();
        let fourth = {
            let w = Arc::clone(&w);
            std::thread::spawn(move || w.write(t4, b"4".to_vec()))
        };
        entered_rx.recv().unwrap();
        let again = {
            let w = Arc::clone(&w);
            std::thread::spawn(move || w.write(t4, b"x".to_vec()))
        };
        std::thread::sleep(Duration::from_millis(100));
        release_tx.send(()).unwrap();
        drop(release_tx);
        assert!(fourth.join().is_err());
        let err = again.join().unwrap().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Other);
        assert_eq!(err.to_string(), "the write stopped on a panic");

        *w.before_disk.lock() = None;
        let t5 = w.ticket();
        assert_eq!(t5, 5);
        w.write(t5, b"5".to_vec()).unwrap();
        assert_eq!(std::fs::read(w.path()).unwrap(), b"5");
    }

    #[test]
    fn reaching_the_disk_with_a_lock_held_panics() {
        let d = dir();
        let f = d.path().join("f");
        std::fs::write(&f, b"x").unwrap();
        let w = Writer::new(d.path().join("w"));
        let t = w.ticket();
        w.write(t, b"1".to_vec()).unwrap();
        let lock = Lock::new(0u8);
        {
            let _g = lock.lock();
            assert!(panics(|| write_atomic(&f, b"y")));
            assert!(panics(|| read_file(&f)));
            assert!(panics(|| read_dir("t", d.path())));
            assert!(panics(|| modified("t", &f)));
            assert!(panics(|| remove("t", &d.path().join("none"), false)));
            assert!(panics(|| w.write(1, b"1".to_vec())));
        }
        no_lock_held_message(&f);
        assert_eq!(std::fs::read(&f).unwrap(), b"x");
        write_atomic(&f, b"y").unwrap();
        assert_eq!(read_file(&f).unwrap(), b"y");
        assert!(read_dir("t", d.path()).is_some());
        assert!(modified("t", &f).is_some());
        assert!(remove("t", &f, false));
        w.write(1, b"1".to_vec()).unwrap();
        no_lock_held(&f);
    }

    fn no_lock_held_message(f: &Path) {
        let lock = Lock::new(());
        // `unlocked` gives the lock back for its closure and takes it again after.
        let mut g = lock.lock();
        let err = catch_unwind(AssertUnwindSafe(|| no_lock_held(f))).unwrap_err();
        let text = err.downcast_ref::<String>().cloned().unwrap_or_default();
        assert_eq!(
            text,
            format!("{}: reached with 1 lock(s) held (E21)", f.display())
        );
        LockGuard::unlocked(&mut g, || no_lock_held(f));
        assert!(panics(|| no_lock_held(f)));
        let r = catch_unwind(AssertUnwindSafe(|| {
            LockGuard::unlocked(&mut g, || panic!("inside"))
        }));
        assert!(r.is_err());
        assert!(panics(|| no_lock_held(f)));
    }

    #[test]
    fn a_write_that_fails_says_so_and_the_next_one_goes_on() {
        let d = dir();
        let parent = d.path().join("parent");
        std::fs::write(&parent, b"in the way").unwrap();
        let w = Writer::new(parent.join("x"));
        let t1 = w.ticket();
        assert!(w.write(t1, b"1".to_vec()).is_err());
        std::fs::remove_file(&parent).unwrap();
        let t2 = w.ticket();
        w.write(t2, b"2".to_vec()).unwrap();
        assert_eq!(std::fs::read(parent.join("x")).unwrap(), b"2");
    }

    #[test]
    fn a_file_set_aside_keeps_its_bytes_beside_it() {
        let d = dir();
        let p = d.path().join("a.json");
        std::fs::write(&p, b"{").unwrap();
        let bad = set_aside(&p, "t", &"broken").unwrap();
        assert_eq!(bad, d.path().join("a.json.bad"));
        assert!(!p.exists());
        assert_eq!(std::fs::read(&bad).unwrap(), b"{");
        let lines = crate::log::take_logged();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("WARN t: "), "{lines:?}");
        assert!(lines[0].contains("broken; set aside as "), "{lines:?}");
    }

    #[test]
    fn a_second_file_set_aside_keeps_the_first() {
        let d = dir();
        let p = d.path().join("a.json");
        std::fs::write(&p, b"1").unwrap();
        set_aside(&p, "t", &"x").unwrap();
        std::fs::write(&p, b"2").unwrap();
        let second = set_aside(&p, "t", &"x").unwrap();
        assert_eq!(second, d.path().join("a.json.bad.2"));
        assert_eq!(std::fs::read(d.path().join("a.json.bad")).unwrap(), b"1");
        assert_eq!(std::fs::read(d.path().join("a.json.bad.2")).unwrap(), b"2");
    }

    #[test]
    fn one_that_cannot_be_set_aside_is_left_as_it_is() {
        let d = dir();
        let p = d.path().join("a.json");
        std::fs::write(&p, b"{").unwrap();
        take_every_aside_name(&p);
        let found = Found::default();
        let k = load_json::<Vec<u32>>("t", &p, &found);
        assert_eq!(k, Kept::Unreadable);
        assert!(!k.writable());
        assert_eq!(std::fs::read(&p).unwrap(), b"{");
        assert_eq!(
            std::fs::read(d.path().join("a.json.bad.9999")).unwrap(),
            b"kept before"
        );
        let lines = crate::log::take_logged();
        assert!(
            lines.iter().any(|l| l.contains("too many kept already")),
            "{lines:?}"
        );
        assert_eq!(
            unused(&d.path().join("fresh")),
            Some(d.path().join("fresh"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn one_whose_move_is_refused_is_left_as_it_is() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = dir();
        let p = d.path().join("a.json");
        std::fs::write(&p, b"{").unwrap();
        let _held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&p)
            .unwrap();
        let found = Found::default();
        let k = load_json::<Vec<u32>>("t", &p, &found);
        assert_eq!(k, Kept::Unreadable);
        assert!(!k.writable());
        assert!(!d.path().join("a.json.bad").exists());
        let lines = crate::log::take_logged();
        assert!(
            lines.iter().any(|l| l.contains("could not be set aside")),
            "{lines:?}"
        );
        drop(_held);
        assert_eq!(std::fs::read(&p).unwrap(), b"{");
    }

    #[test]
    fn what_was_set_aside_or_left_is_kept_for_the_page() {
        let d = dir();
        let p = d.path().join("a.json");
        let found = Found::default();
        assert_eq!(load_json::<Vec<u32>>("t", &p, &found), Kept::Missing);
        assert!(found.told().is_empty());

        std::fs::write(&p, b"{damaged").unwrap();
        load_json::<Vec<u32>>("t", &p, &found);
        let told = found.told();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].r#where, "kept:a.json");
        assert_eq!(
            told[0].message,
            Msg::with(
                "err.kept.setAside",
                &[("file", &"a.json"), ("aside", &"a.json.bad")]
            )
        );

        std::fs::write(&p, b"{damaged").unwrap();
        take_every_aside_name(&p);
        load_json::<Vec<u32>>("t", &p, &found);
        let told = found.told();
        assert_eq!(told.len(), 1);
        assert_eq!(
            told[0].message,
            Msg::with("err.kept.notSetAside", &[("file", &"a.json")])
        );

        let sub = d.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let folder = sub.join("b.json");
        std::fs::create_dir(&folder).unwrap();
        load_json::<Vec<u32>>("t", &folder, &found);
        let told = found.told();
        assert_eq!(told.len(), 2);
        assert_eq!(told[0].r#where, "kept:a.json");
        assert_eq!(told[1].r#where, "kept:b.json");
        assert_eq!(
            told[1].message,
            Msg::with("err.kept.unreadable", &[("file", &"b.json")])
        );

        assert!(Found::default().told().is_empty());
    }

    #[test]
    fn a_json_file_reads_or_is_set_aside() {
        let d = dir();
        let p = d.path().join("a.json");
        let found = Found::default();
        assert_eq!(load_json::<Vec<u32>>("t", &p, &found), Kept::Missing);
        std::fs::write(&p, b"[1,2] \n").unwrap();
        let k = load_json::<Vec<u32>>("t", &p, &found);
        assert_eq!(k, Kept::Read(vec![1, 2]));
        assert!(k.writable());
        assert_eq!(k.or_default(), vec![1, 2]);
        std::fs::write(&p, br#"{"a":1}"#).unwrap();
        let k = load_json::<Vec<u32>>("t", &p, &found);
        assert_eq!(k, Kept::SetAside(d.path().join("a.json.bad")));
        assert!(k.writable());
        assert_eq!(k.read(), None);
        assert_eq!(
            std::fs::read(d.path().join("a.json.bad")).unwrap(),
            br#"{"a":1}"#
        );
        let folder = d.path().join("dir.json");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(
            load_json::<Vec<u32>>("t", &folder, &found),
            Kept::Unreadable
        );
        std::fs::write(&p, b"").unwrap();
        let k: Kept<Vec<u32>> = load_json("t", &p, &found);
        assert_eq!(k, Kept::SetAside(d.path().join("a.json.bad.2")));
        let lines = crate::log::take_logged();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("EOF while parsing a value at line 1 column 0")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_file_is_replaced_whole_and_nothing_stays_beside_it() {
        let d = dir();
        let p = d.path().join("sub/f");
        write_atomic(&p, b"first").unwrap();
        write_atomic(&p, b"second").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"second");
        assert_eq!(entries(&d.path().join("sub")), vec!["f"]);
        write_atomic(&p, b"").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"");
        std::fs::create_dir(d.path().join("isdir")).unwrap();
        assert!(write_atomic(&d.path().join("isdir"), b"x").is_err());
        assert_eq!(entries(d.path()), vec!["isdir", "sub"]);
    }

    #[test]
    fn writers_of_one_file_at_once_each_land_whole() {
        let d = dir();
        let p = d.path().join("f");
        let handles: Vec<_> = (0..8u8)
            .map(|i| {
                let p = p.clone();
                std::thread::spawn(move || {
                    let letter = b'a' + i;
                    for _ in 0..50 {
                        write_atomic(&p, &vec![letter; 64 * 1024]).unwrap();
                        let got = read_file(&p).unwrap();
                        assert_eq!(got.len(), 64 * 1024);
                        assert!(got.iter().all(|&b| b == got[0]));
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(entries(d.path()), vec!["f"]);
    }

    #[test]
    fn the_latest_handed_to_write_latest_is_kept() {
        let d = dir();
        let p = d.path().join("sub/latest");
        let pending: Pending = Arc::new(Mutex::new((None, false)));
        for i in 0..20 {
            write_latest(&pending, &p, format!("{i}").into_bytes(), "t");
        }
        let start = Instant::now();
        while pending.lock().1 {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(std::fs::read(&p).unwrap(), b"19");
        // A failing path does not stop the thread from finishing.
        let blocked = d.path().join("sub/latest/x");
        write_latest(&pending, &blocked, b"x".to_vec(), "t");
        let start = Instant::now();
        while pending.lock().1 {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn unused_counts_up_from_the_plain_name() {
        let d = dir();
        let p = d.path().join("n");
        assert_eq!(unused(&p), Some(p.clone()));
        std::fs::write(&p, b"").unwrap();
        assert_eq!(unused(&p), Some(d.path().join("n.2")));
        std::fs::write(d.path().join("n.2"), b"").unwrap();
        assert_eq!(unused(&p), Some(d.path().join("n.3")));
        assert_eq!(crate::log::take_logged().len(), 0);
    }

    #[test]
    fn a_writer_hands_out_tickets_from_one_and_remembers_its_path() {
        let d = dir();
        let w = Writer::new(d.path().join("w"));
        assert_eq!((w.ticket(), w.ticket()), (1, 2));
        assert_eq!(w.path(), d.path().join("w"));
        w.write(0, b"x".to_vec()).unwrap();
        assert!(!d.path().join("w").exists());
    }
}
