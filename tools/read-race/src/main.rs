//! Stress for app #221 R1: several writers replace one file with `write_atomic` (copied verbatim from mmk-app
//! a996994 / 80842d1, identical in both) and read it back after each write, as the app's
//! `writers_of_one_file_at_once_each_land_whole` test does, but many more times. `old` reads with `std::fs::read`
//! (80842d1); `new` reads with `read_file` (copied verbatim from a996994). Counts the reads that failed, by error.
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

mod log {
    pub fn warn(_a: std::fmt::Arguments) {}
}
fn remove(_what: &str, path: &Path, _dir: bool) {
    let _ = std::fs::remove_file(path);
}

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

/// The bytes of the file at `path`. On Windows a file is refused (access denied) for the moment another writer's
/// [`write_atomic`] is putting a new one in its place; that is tried again for up to about 0.1 s, so a reader is not
/// told a file it can read is unreadable. A file still refused after that is reported as refused.
pub fn read_file(path: impl AsRef<Path>) -> std::io::Result<Vec<u8>> {
    let path = path.as_ref();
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

fn run(mode: &str, writers: usize, iters: usize) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.json");
    let bodies: Vec<Vec<u8>> = (0..writers as u8).map(|i| vec![b'a' + i; 64 * 1024]).collect();
    let (denied, other, wfail, mixed) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let start = std::time::Instant::now();
    std::thread::scope(|s| {
        for body in &bodies {
            let (path, denied, other, wfail, mixed) = (&path, &denied, &other, &wfail, &mixed);
            s.spawn(move || {
                for _ in 0..iters {
                    if write_atomic(path, body).is_err() {
                        wfail.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    let r = if mode == "old" { std::fs::read(path) } else { read_file(path) };
                    match r {
                        Ok(b) => {
                            if !(b.len() == 64 * 1024 && b.iter().all(|&c| c == b[0])) {
                                mixed.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                            denied.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(e) => {
                            eprintln!("{mode}: other read error: {e}");
                            other.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
    });
    println!(
        "{mode} writers={writers} iters={iters} reads={} denied={} other={} write_failed={} mixed={} secs={:.1}",
        writers * iters,
        denied.into_inner(),
        other.into_inner(),
        wfail.into_inner(),
        mixed.into_inner(),
        start.elapsed().as_secs_f64()
    );
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let writers: usize = a.get(1).map_or(4, |v| v.parse().unwrap());
    let iters: usize = a.get(2).map_or(2000, |v| v.parse().unwrap());
    let rounds: usize = a.get(3).map_or(3, |v| v.parse().unwrap());
    for _ in 0..rounds {
        run("old", writers, iters);
        run("new", writers, iters);
    }
}
