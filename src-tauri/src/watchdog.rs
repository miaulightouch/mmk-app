//! Notices a capture loop that has stopped running (a lock nobody releases, a call that never returns). The loop
//! beats at the top of each round; a thread beside it looks every second, and a loop silent for [`STALL`] is said in
//! the log (with, when the `deadlock_detection` setting is on, the threads parking_lot finds deadlocked) and in the status bar, until it beats again.
//!
//! The window's thread is watched too ([`main_thread`]): it runs the windows, the tray and every command that is not
//! async, so while it waits for anything Windows calls the app hung, and closes it when asked to (12/11: a save of
//! the settings was followed by that, the log saying nothing of why). It is asked to beat; silent for
//! [`MainLimits::stall`] it is said in the log with the locks held then, and still silent at [`MainLimits::dump`], the
//! threads of the app and where each one is are written to a dump file, to be read with a debugger.
use crate::engine::{Status, WarnKind, set_warning};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;

/// A loop round takes at most a few hundred ms (it waits 50 ms for events), so this is far beyond a slow one.
pub const STALL: Duration = Duration::from_secs(15);

/// When the loop last beat, in ms since the epoch (0: it is not running).
#[derive(Default)]
pub struct Heartbeat(AtomicU64);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Heartbeat {
    pub fn beat(&self) {
        self.0.store(now_ms(), Ordering::Relaxed);
    }

    /// The loop is not running (the next beat starts it again).
    pub fn pause(&self) {
        self.0.store(0, Ordering::Relaxed);
    }

    /// How long ago the last beat was; `None` when the loop is not running.
    pub fn silent_for(&self) -> Option<Duration> {
        self.silent_at(now_ms())
    }

    fn silent_at(&self, now: u64) -> Option<Duration> {
        match self.0.load(Ordering::Relaxed) {
            0 => None,
            t => Some(Duration::from_millis(now.saturating_sub(t))),
        }
    }
}

/// The watchdog's thread ends when this is dropped.
pub struct Guard(Arc<AtomicBool>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub fn start(hb: Arc<Heartbeat>, status: Arc<Mutex<Status>>, app: AppHandle) -> Guard {
    let done = Arc::new(AtomicBool::new(false));
    let d = done.clone();
    let spawned = std::thread::Builder::new()
        .name("mmk-watchdog".into())
        .spawn(move || {
            // What the log has been told, and what the bar shows: apart, so a bar not reached (its lock held) is
            // tried again the next second instead of being left wrong.
            let (mut logged, mut shown) = (false, false);
            while !d.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(1));
                let now = hb.silent_for().filter(|s| *s >= STALL);
                if now.is_some() == logged && now.is_some() == shown {
                    continue;
                }
                if now.is_some() != logged {
                    logged = now.is_some();
                    match now {
                        Some(silent) => {
                            crate::log::error(format_args!(
                                "watchdog: the capture loop has not run for {} s",
                                silent.as_secs()
                            ));
                            report_deadlocks();
                        }
                        None => {
                            crate::log::info(format_args!("watchdog: the capture loop runs again"))
                        }
                    }
                }
                // The status lock may be the one that is stuck: waited for a while, not for ever.
                if let Some(mut s) = status.try_lock_for(Duration::from_secs(2)) {
                    let detail = now.map(|d| format!("{} s", d.as_secs()));
                    set_warning(&mut s.warnings, WarnKind::Stalled, detail);
                    crate::web::emit(&app, "status", s.clone());
                    shown = now.is_some();
                }
            }
        });
    if let Err(e) = spawned {
        crate::log::error(format_args!("watchdog: cannot start: {e}"));
    }
    Guard(done)
}

/// Whether the `deadlock_detection` setting is on (`Engine::apply` sets it, at start and when settings are saved).
static DEADLOCK_DETECTION: AtomicBool = AtomicBool::new(false);

/// Follow the `deadlock_detection` setting. parking_lot's detector is compiled into every build and keeps track of
/// locks all the time (it cannot be switched at run time); the setting only decides whether a stall asks it who waits
/// on whom.
pub fn set_deadlock_detection(on: bool) {
    DEADLOCK_DETECTION.store(on, Ordering::Relaxed);
}

/// Deadlocked threads and where each waits (parking_lot's detector), when the setting is on.
fn report_deadlocks() {
    if !DEADLOCK_DETECTION.load(Ordering::Relaxed) {
        return;
    }
    let groups = parking_lot::deadlock::check_deadlock();
    if groups.is_empty() {
        crate::log::warn(format_args!(
            "watchdog: no deadlock found (a slow call, or a lock of std)"
        ));
    }
    for (i, threads) in groups.iter().enumerate() {
        for t in threads {
            crate::log::error(format_args!(
                "watchdog: deadlock {i}: thread {:?}\n{:?}",
                t.thread_id(),
                t.backtrace()
            ));
        }
    }
}

/// How the window's thread is watched: asked to beat every `ping`, said stalled once silent for `stall`, dumped once
/// silent for `dump`.
#[derive(Clone, Copy)]
pub struct MainLimits {
    pub ping: Duration,
    pub stall: Duration,
    pub dump: Duration,
}

/// Windows calls a window hung once its thread has not read its messages for 5 s ("IsHungAppWindow"); said before
/// that, as a window made or a file read on that thread takes well under it. The dump is taken once the wait is long
/// enough that the window has been shown as not responding for a while (the 12/11 one was closed within 34 s).
pub const MAIN: MainLimits = MainLimits {
    ping: Duration::from_millis(500),
    stall: Duration::from_secs(3),
    dump: Duration::from_secs(10),
};

/// The dumps kept (each a few MB): the newest ones.
pub const DUMPS_KEPT: usize = 3;

/// What watching a thread calls for, as its silence goes on and ends.
#[derive(Debug, PartialEq)]
enum Said {
    /// Silent this long, past the stall: said once.
    Stalled(Duration),
    /// Silent past the dump's limit: taken once.
    Dump(Duration),
    /// It beats again, after being silent at least this long.
    Again(Duration),
}

/// One silence followed: whether it was said, dumped, and the longest seen.
#[derive(Default)]
struct Silence {
    stalled: bool,
    dumped: bool,
    longest: Duration,
}

impl Silence {
    /// The silence now (`None`: the thread is not watched yet).
    fn step(&mut self, silent: Option<Duration>, l: &MainLimits) -> Option<Said> {
        let silent = silent.unwrap_or_default();
        if silent < l.stall {
            let was = std::mem::take(self);
            return was.stalled.then_some(Said::Again(was.longest));
        }
        // A silence only grows until the next beat: the last seen is the longest.
        self.longest = silent;
        if !self.stalled {
            self.stalled = true;
            return Some(Said::Stalled(silent));
        }
        if silent >= l.dump && !self.dumped {
            self.dumped = true;
            return Some(Said::Dump(silent));
        }
        None
    }
}

/// A lock the app's threads share, by name, and whether it is held now.
pub type Held = Vec<(&'static str, bool)>;

/// Watch the window's thread. `post` hands a task to it (false: it is gone, the app ending; the watch ends then);
/// `held` names the shared locks and which are held; dumps go to `dumps`.
pub fn main_thread(
    post: impl Fn(Box<dyn FnOnce() + Send>) -> bool + Send + 'static,
    held: impl Fn() -> Held + Send + 'static,
    dumps: std::path::PathBuf,
) {
    let spawned = std::thread::Builder::new()
        .name("mmk-main-watchdog".into())
        .spawn(move || {
            watch_main(&MAIN, post, std::thread::sleep, |said| match said {
                Said::Stalled(silent) => {
                    let (now, free) = held_names(held());
                    crate::log::error(format_args!(
                        "watchdog: the window's thread has not run for {} s; locks held now: [{now}], free: [{free}]",
                        silent.as_secs()
                    ));
                    report_deadlocks();
                }
                Said::Dump(silent) => match dump(&dumps) {
                    Ok(path) => crate::log::error(format_args!(
                        "watchdog: the window's thread is still stuck after {} s; where every thread is: {}",
                        silent.as_secs(),
                        path.display()
                    )),
                    Err(e) => crate::log::error(format_args!(
                        "watchdog: the window's thread is still stuck after {} s; no dump: {e}",
                        silent.as_secs()
                    )),
                },
                Said::Again(longest) => crate::log::info(format_args!(
                    "watchdog: the window's thread runs again, after at least {} s",
                    longest.as_secs()
                )),
            })
        });
    if let Err(e) = spawned {
        crate::log::error(format_args!("watchdog: the window's: cannot start: {e}"));
    }
}

/// The names of the locks held, and of those free, each joined for the log.
fn held_names(held: Held) -> (String, String) {
    let (now, free): (Held, Held) = held.into_iter().partition(|(_, h)| *h);
    let names = |v: &Held| v.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
    (names(&now), names(&free))
}

/// When the window's thread last beat, on a clock that never goes back or jumps with the system time.
struct MainBeat {
    start: Instant,
    /// Ms since `start`.
    last: AtomicU64,
}

impl MainBeat {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            last: AtomicU64::new(0),
        }
    }

    fn beat(&self) {
        self.last
            .store(self.start.elapsed().as_millis() as u64, Ordering::Relaxed);
    }

    fn silent_for(&self) -> Duration {
        let now = self.start.elapsed().as_millis() as u64;
        Duration::from_millis(now.saturating_sub(self.last.load(Ordering::Relaxed)))
    }
}

/// Ask the thread to beat (one task at a time: a stuck thread is not handed a pile of them) and say what its
/// silence calls for, until `post` fails. `pause` waits between rounds.
///
/// A round that came long after the one before (past the stall) means the watch itself did not run: the PC slept,
/// or the whole process was held. The window's thread did not run either, through no fault of its own: its silence
/// is counted again from then.
fn watch_main(
    l: &MainLimits,
    post: impl Fn(Box<dyn FnOnce() + Send>) -> bool,
    mut pause: impl FnMut(Duration),
    mut say: impl FnMut(Said),
) {
    let hb = Arc::new(MainBeat::new());
    let asked = Arc::new(AtomicBool::new(false));
    let mut silence = Silence::default();
    let mut round = Instant::now();
    loop {
        if round.elapsed() >= l.stall {
            hb.beat();
        }
        round = Instant::now();
        if !asked.swap(true, Ordering::AcqRel) {
            let (hb, asked) = (hb.clone(), asked.clone());
            let task: Box<dyn FnOnce() + Send> = Box::new(move || {
                hb.beat();
                asked.store(false, Ordering::Release);
            });
            if !post(task) {
                return;
            }
        }
        if let Some(said) = silence.step(Some(hb.silent_for()), l) {
            say(said);
        }
        pause(l.ping);
    }
}

/// The names of the dumps in a folder to delete, keeping the newest `keep` (their names start with the time).
fn beyond_kept(mut names: Vec<String>, keep: usize) -> Vec<String> {
    names.retain(|n| n.starts_with("hang-") && n.ends_with(".dmp"));
    names.sort();
    let over = names.len().saturating_sub(keep);
    names.truncate(over);
    names
}

/// The app's threads and their stacks, written to `<dir>/hang-<ms since the epoch>.dmp`; older dumps beyond
/// [`DUMPS_KEPT`] are deleted.
#[cfg(windows)]
fn dump(dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Diagnostics::Debug::{
        MiniDumpNormal, MiniDumpWithThreadInfo, MiniDumpWriteDump,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};
    crate::fs::no_lock_held(dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("hang-{:013}.dmp", now_ms()));
    let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    // SAFETY: the process's own pseudo handle, and a file handle that is open until `file` is dropped below; no
    // exception, user stream or callback is passed.
    let ok = unsafe {
        MiniDumpWriteDump(
            GetCurrentProcess(),
            GetCurrentProcessId(),
            file.as_raw_handle(),
            MiniDumpNormal | MiniDumpWithThreadInfo,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    let failed = (ok == 0).then(std::io::Error::last_os_error);
    drop(file);
    if let Some(e) = failed {
        crate::fs::remove("watchdog dump", &path, false);
        return Err(e.to_string());
    }
    if let Some(rd) = crate::fs::read_dir("watchdog dumps", dir) {
        let names = rd
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        for n in beyond_kept(names, DUMPS_KEPT) {
            crate::fs::remove("watchdog dump", &dir.join(n), false);
        }
    }
    Ok(path)
}

#[cfg(not(windows))]
fn dump(_dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
    Err("dumps are written on Windows only".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loop_that_does_not_run_is_not_silent_and_a_beat_ages() {
        let hb = Heartbeat::default();
        assert_eq!(hb.silent_for(), None);
        hb.beat();
        let t = hb.0.load(Ordering::Relaxed);
        assert_eq!(hb.silent_at(t + 20_000), Some(Duration::from_secs(20)));
        assert!(hb.silent_at(t + 20_000).unwrap() >= STALL);
        assert!(hb.silent_at(t + 100).unwrap() < STALL);
        hb.pause();
        assert_eq!(hb.silent_for(), None);
    }

    const QUICK: MainLimits = MainLimits {
        ping: Duration::from_millis(10),
        stall: Duration::from_millis(100),
        dump: Duration::from_millis(250),
    };

    #[test]
    fn a_silence_is_said_once_dumped_once_and_its_end_said() {
        let ms = Duration::from_millis;
        let mut s = Silence::default();
        assert_eq!(s.step(None, &QUICK), None);
        assert_eq!(s.step(Some(ms(99)), &QUICK), None);
        assert_eq!(s.step(Some(ms(100)), &QUICK), Some(Said::Stalled(ms(100))));
        assert_eq!(s.step(Some(ms(200)), &QUICK), None);
        assert_eq!(s.step(Some(ms(250)), &QUICK), Some(Said::Dump(ms(250))));
        assert_eq!(s.step(Some(ms(900)), &QUICK), None);
        assert_eq!(s.step(Some(ms(5)), &QUICK), Some(Said::Again(ms(900))));
        // Over: the next silence is said again from the start.
        assert_eq!(s.step(Some(ms(5)), &QUICK), None);
        assert_eq!(s.step(Some(ms(120)), &QUICK), Some(Said::Stalled(ms(120))));
        // Dumped again: each silence gets its own.
        assert_eq!(s.step(Some(ms(300)), &QUICK), Some(Said::Dump(ms(300))));
        assert_eq!(s.step(Some(ms(10)), &QUICK), Some(Said::Again(ms(300))));
    }

    /// The window's thread, faked: runs what it is handed while `stuck` is false; handed tasks wait meanwhile.
    fn fake_main(
        stuck: Arc<AtomicBool>,
        posted: Arc<AtomicU64>,
    ) -> impl Fn(Box<dyn FnOnce() + Send>) -> bool {
        let (tx, rx) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        std::thread::spawn(move || {
            for task in rx {
                while stuck.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                task();
            }
        });
        move |task| {
            posted.fetch_add(1, Ordering::Relaxed);
            tx.send(task).is_ok()
        }
    }

    #[test]
    fn a_stuck_window_thread_is_said_dumped_and_seen_running_again() {
        let stuck = Arc::new(AtomicBool::new(false));
        let posted = Arc::new(AtomicU64::new(0));
        let post = fake_main(stuck.clone(), posted.clone());
        let said = Arc::new(Mutex::new(vec![]));
        let (s, st) = (said.clone(), stuck.clone());
        let watch = std::thread::spawn(move || {
            let started = std::time::Instant::now();
            watch_main(
                &QUICK,
                |task| started.elapsed() < Duration::from_millis(1500) && post(task),
                std::thread::sleep,
                |x| s.lock().push(x),
            )
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(said.lock().is_empty(), "a thread that runs is not said");
        let before = posted.load(Ordering::Relaxed);
        st.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(600));
        assert!(
            posted.load(Ordering::Relaxed) <= before + 1,
            "a stuck thread is handed one task, not one each round"
        );
        stuck.store(false, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(200));
        let got = said.lock();
        assert!(
            matches!(got.as_slice(), [Said::Stalled(a), Said::Dump(b), Said::Again(c)]
                if *a >= QUICK.stall && *b >= QUICK.dump && *c >= QUICK.dump),
            "{got:?}"
        );
        drop(got);
        watch.join().unwrap();
    }

    #[test]
    fn the_newest_dumps_are_kept_and_nothing_else_is_touched() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let all = names(&[
            "hang-0000000000003.dmp",
            "hang-0000000000001.dmp",
            "notes.txt",
            "hang-0000000000004.dmp",
            "hang-0000000000002.dmp",
        ]);
        assert_eq!(beyond_kept(all, 3), names(&["hang-0000000000001.dmp"]));
        assert!(beyond_kept(names(&["hang-1.dmp", "other.dmp"]), 3).is_empty());
        // Only `hang-*.dmp` is ever picked, however few are kept.
        assert_eq!(
            beyond_kept(
                names(&["a.dmp", "hang-1.dmp", "hang-0.txt", "hang-2.dmp"]),
                1
            ),
            names(&["hang-1.dmp"])
        );
    }

    #[test]
    fn the_locks_held_and_the_free_ones_are_named_apart() {
        let (now, free) = held_names(vec![
            ("config", false),
            ("tracker", true),
            ("store", true),
            ("status", false),
        ]);
        assert_eq!(now, "tracker, store");
        assert_eq!(free, "config, status");
        assert_eq!(held_names(vec![]), (String::new(), String::new()));
    }

    #[test]
    fn a_pc_that_slept_is_not_a_stuck_window_thread() {
        // Asleep, neither the watch nor the window's thread runs: faked by holding both for 400 ms at once. On
        // waking the watch looks first, before the window's thread has run its task (it is let go only after).
        let stuck = Arc::new(AtomicBool::new(false));
        let post = fake_main(stuck.clone(), Arc::new(AtomicU64::new(0)));
        let said = Arc::new(Mutex::new(vec![]));
        let s = said.clone();
        let started = std::time::Instant::now();
        let mut slept = false;
        watch_main(
            &QUICK,
            |task| started.elapsed() < Duration::from_millis(900) && post(task),
            |d| {
                if slept {
                    stuck.store(false, Ordering::Relaxed);
                } else if started.elapsed() >= Duration::from_millis(200) {
                    slept = true;
                    stuck.store(true, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(400));
                    return;
                }
                std::thread::sleep(d);
            },
            |x| s.lock().push(x),
        );
        assert!(slept);
        assert!(said.lock().is_empty(), "{:?}", said.lock());
    }
}
