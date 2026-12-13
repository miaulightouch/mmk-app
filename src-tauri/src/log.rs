//! The app's log file: `mmk.log` in the data folder, one line per entry, moved to `mmk.old.log` when it would pass 1 MiB.
//! Spec: spec/fs-log-msg.md. The rotation is tested against the old code in tests/oracle_v0 (it needs the global log).

use std::fmt::Arguments;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;

const MAX: u64 = 1 << 20;

struct Log {
    path: PathBuf,
    file: File,
    len: u64,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);
static STDERR: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
thread_local! {
    static LOGGED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub fn take_logged() -> Vec<String> {
    LOGGED.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

pub fn set_stderr(on: bool) {
    STDERR.store(on, Ordering::Relaxed);
}

fn open(path: &Path) -> std::io::Result<Log> {
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let len = file.metadata()?.len();
    Ok(Log {
        path: path.to_path_buf(),
        file,
        len,
    })
}

pub fn init(dir: &Path) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!("log: {}: {e}", dir.display());
    }
    let path = dir.join("mmk.log");
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.len() > MAX
        && let Err(e) = std::fs::rename(&path, dir.join("mmk.old.log"))
    {
        eprintln!("log: {}: {e}", path.display());
    }
    match open(&path) {
        Ok(log) => *LOG.lock() = Some(log),
        Err(e) => eprintln!("log: {e}"),
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        error(format_args!("panic: {p}"));
        previous(p);
    }));
    info(format_args!("MMK {} started", env!("CARGO_PKG_VERSION")));
    info(format_args!(
        "build: commit {}, pid {}",
        crate::COMMIT,
        std::process::id()
    ));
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

fn write(level: &str, msg: Arguments) {
    #[cfg(test)]
    LOGGED.with(|l| l.borrow_mut().push(format!("{level} {msg}")));
    let line = format!(
        "{} {level} {msg}\n",
        crate::engine::local_time(mmk_meter::view::unix_now())
    );
    if STDERR.load(Ordering::Relaxed) {
        eprint!("{line}");
    }
    let mut guard = LOG.lock();
    if let Some(log) = guard.as_ref()
        && log.len + line.len() as u64 > MAX
    {
        let old = guard.take().expect("checked above");
        let path = old.path.clone();
        drop(old);
        if let Err(e) = std::fs::rename(&path, path.with_file_name("mmk.old.log")) {
            eprintln!("log: {}: {e}", path.display());
        }
        match open(&path) {
            Ok(log) => *guard = Some(log),
            Err(e) => eprintln!("log: {}: {e}", path.display()),
        }
    }
    let Some(log) = guard.as_mut() else {
        return;
    };
    match log.file.write_all(line.as_bytes()) {
        Ok(()) => log.len += line.len() as u64,
        Err(e) => eprint!("log: {e}: {line}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_noted_for_the_test_with_its_level() {
        info(format_args!("a {}", 1));
        warn(format_args!("b"));
        error(format_args!("c\nd"));
        assert_eq!(take_logged(), vec!["INFO a 1", "WARN b", "ERROR c\nd"]);
        assert!(take_logged().is_empty());
    }
}
