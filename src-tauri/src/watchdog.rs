//! Notices a capture loop that has stopped running (a lock nobody releases, a call that never returns). The loop
//! beats at the top of each round; a thread beside it looks every second, and a loop silent for [`STALL`] is said in
//! the log (with, in dev builds, the threads parking_lot finds deadlocked) and in the status bar, until it beats again.
use crate::engine::{Status, WarnKind, set_warning};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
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

/// Deadlocked threads and where each waits (parking_lot's detector, on in dev builds).
#[cfg(feature = "dev")]
fn report_deadlocks() {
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

#[cfg(not(feature = "dev"))]
fn report_deadlocks() {}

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
}
