//! A plain log file (`mmk.log` in the app's local data folder), so problems can be looked into
//! afterwards: one line per entry with the local time. The file is started over when it grows past
//! `MAX`, keeping the one before as `mmk.old.log`.

use parking_lot::Mutex;
use std::fmt::Arguments;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

const MAX: u64 = 1 << 20;

struct Log {
    path: PathBuf,
    file: File,
    len: u64,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// Also write each line to stderr (the `log_to_stderr` setting: `Engine::apply` and the start of the app set it).
static STDERR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_stderr(on: bool) {
    STDERR.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn open(path: &Path) -> std::io::Result<Log> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let len = file.metadata()?.len();
    Ok(Log {
        path: path.to_path_buf(),
        file,
        len,
    })
}

/// Log to `dir/mmk.log` from now on; a panic is logged too before the program ends.
pub fn init(dir: &Path) {
    // The log is not there yet: what goes wrong making it is said on stderr.
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!("log: {}: {e}", dir.display());
    }
    let path = dir.join("mmk.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX)
        && let Err(e) = std::fs::rename(&path, dir.join("mmk.old.log"))
    {
        eprintln!("log: {}: {e}", path.display());
    }
    match open(&path) {
        Ok(l) => *LOG.lock() = Some(l),
        Err(e) => eprintln!("log: {e}"),
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        error(format_args!("panic: {p}"));
        default(p);
    }));
    info(format_args!("MMK {} started", env!("CARGO_PKG_VERSION")));
    info(format_args!(
        "build: commit {}, pid {}",
        crate::COMMIT,
        std::process::id()
    ));
}

#[cfg(test)]
thread_local! {
    /// The lines logged on this thread (tests only: what a test logs is not mixed with another's).
    static LOGGED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The lines logged on this thread since it was last called (`<LEVEL> <message>`), taken.
#[cfg(test)]
pub fn take_logged() -> Vec<String> {
    LOGGED.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

fn write(level: &str, msg: Arguments) {
    #[cfg(test)]
    LOGGED.with(|l| l.borrow_mut().push(format!("{level} {msg}")));
    let line = format!(
        "{} {level} {msg}\n",
        crate::engine::local_time(mmk_meter::view::unix_now())
    );
    if STDERR.load(std::sync::atomic::Ordering::Relaxed) {
        eprint!("{line}");
    }
    let mut g = LOG.lock();
    if g.as_ref().is_some_and(|l| l.len + line.len() as u64 > MAX) {
        // Closed first: an open file cannot be renamed on Windows.
        let path = g.take().unwrap().path;
        // The log itself is what fails: said on stderr, the only place left.
        if let Err(e) = std::fs::rename(&path, path.with_file_name("mmk.old.log")) {
            eprintln!("log: {}: {e}", path.display());
        }
        *g = open(&path)
            .map_err(|e| eprintln!("log: {}: {e}", path.display()))
            .ok();
    }
    let Some(l) = g.as_mut() else { return };
    match l.file.write_all(line.as_bytes()) {
        Ok(()) => l.len += line.len() as u64,
        // The line is not lost from stderr (a release build has none open: then it is lost, and only this says so
        // where a console is attached).
        Err(e) => eprint!("log: {e}: {line}"),
    }
}

pub fn info(msg: Arguments) {
    write("INFO", msg);
}

pub fn warn(msg: Arguments) {
    write("WARN", msg);
}

pub fn error(msg: Arguments) {
    write("ERROR", msg);
}
