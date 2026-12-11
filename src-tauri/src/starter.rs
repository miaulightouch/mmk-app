//! Starting capture, one start at a time. The game watch (`watch_game`, every 2 s while capture is not running) and a
//! settings change (`change_config`) both ask for a start; a start first stops capture and then looks for the adapter
//! for a few seconds, during which capture is not running, so the watch used to start it too: two starts, the second
//! stopping the first (seen in the log as `stopped` / `start` / `stopped (0 packets)` / `start` after each save).
//!
//! Here a start asked for while one runs is not run beside it: it is run once more after it, and only if it would
//! change something then, that is, capture is not running, or the settings capture uses changed after the running
//! one was started ([`Starter::changed`]).
use parking_lot::Mutex;

#[derive(Default)]
struct Turn {
    /// A start is running.
    busy: bool,
    /// Another was asked for meanwhile.
    again: bool,
}

#[derive(Default)]
pub struct Starter {
    /// Held only to read or set the flags: never while a start runs.
    turn: Mutex<Turn>,
    /// Counts the changes of the settings capture uses.
    generation: Mutex<u64>,
    /// The generation the capture running now was started with (`None`: none was started yet).
    started: Mutex<Option<u64>>,
}

/// What [`Starter::run`] did for the caller.
#[derive(Debug, PartialEq)]
pub enum Asked<R> {
    /// The caller ran the start(s); the last one's result.
    Ran(R),
    /// Capture runs with the settings as they are: nothing to do.
    Current,
    /// A start was running: it runs once more after it, if need be.
    Queued,
}

/// What is started: the engine (a fake one in tests).
pub trait Capture {
    /// Capturing now.
    fn is_running(&self) -> bool;
    /// Stop capturing (waiting for it to end).
    // Only `restart` stops: the dev replay.
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    fn stop(&self);
}

impl Capture for crate::engine::Engine {
    fn is_running(&self) -> bool {
        crate::engine::Engine::is_running(self)
    }
    fn stop(&self) {
        crate::engine::Engine::stop(self)
    }
}

impl Starter {
    /// Start `capture` with `begin` (Ok(true): started) unless it runs with the settings as they are; asked while
    /// another start runs, that one runs once more after it if need be. Ok(true): capture runs with the settings as
    /// they are; Ok(false): not started (no game yet, or left to the start running).
    pub fn start<E>(
        &self,
        capture: &impl Capture,
        mut begin: impl FnMut() -> Result<bool, E>,
    ) -> Result<bool, E> {
        match self.run(
            || capture.is_running(),
            || {
                let r = begin();
                (matches!(r, Ok(true)), r)
            },
        ) {
            Asked::Ran(r) => r,
            Asked::Current => Ok(true),
            Asked::Queued => Ok(false),
        }
    }

    /// Stop `capture` and start it again with `begin` (another source: `dev_replay`), even if a start running now
    /// starts the one before.
    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    pub fn restart<E>(
        &self,
        capture: &impl Capture,
        begin: impl FnMut() -> Result<bool, E>,
    ) -> Result<bool, E> {
        capture.stop();
        self.changed();
        self.start(capture, begin)
    }

    /// Settings were saved: `restarts` (they change what capture uses) or capture not `live` call for a start
    /// (true); else the capture running goes on as it is.
    pub fn after_save(&self, restarts: bool, live: bool) -> bool {
        if restarts {
            self.changed();
        }
        restarts || !live
    }

    /// The settings capture uses changed: the next start starts it again even if it runs.
    pub fn changed(&self) {
        *self.generation.lock() += 1;
    }

    /// Start capture with `start` (true: started), unless it runs with the settings as they are (`running`); while
    /// another caller's start runs, leave it to that caller to run it once more after its own.
    fn run<R>(&self, running: impl Fn() -> bool, mut start: impl FnMut() -> (bool, R)) -> Asked<R> {
        {
            let mut t = self.turn.lock();
            if t.busy {
                t.again = true;
                return Asked::Queued;
            }
            t.busy = true;
        }
        let mut last = None;
        loop {
            let generation = *self.generation.lock();
            let current = running() && *self.started.lock() == Some(generation);
            if !current {
                let (started, r) = start();
                if started {
                    *self.started.lock() = Some(generation);
                }
                last = Some(r);
            }
            let mut t = self.turn.lock();
            if std::mem::take(&mut t.again) {
                continue;
            }
            t.busy = false;
            break;
        }
        last.map_or(Asked::Current, Asked::Ran)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    /// Long enough for a step of another thread; a test that waits longer has failed (and does not hang).
    const STEP: Duration = Duration::from_secs(10);

    fn next(rx: &Receiver<()>, what: &str) {
        rx.recv_timeout(STEP)
            .unwrap_or_else(|e| panic!("{what}: {e}"));
    }

    /// A capture that only counts.
    #[derive(Default)]
    struct Fake {
        running: AtomicBool,
        stops: AtomicUsize,
        begins: AtomicUsize,
    }

    impl Capture for Fake {
        fn is_running(&self) -> bool {
            self.running.load(Ordering::SeqCst)
        }
        fn stop(&self) {
            self.stops.fetch_add(1, Ordering::SeqCst);
            self.running.store(false, Ordering::SeqCst);
        }
    }

    impl Fake {
        /// A begin that starts it.
        fn begin(&self) -> Result<bool, ()> {
            self.begins.fetch_add(1, Ordering::SeqCst);
            self.running.store(true, Ordering::SeqCst);
            Ok(true)
        }
        fn begins(&self) -> usize {
            self.begins.load(Ordering::SeqCst)
        }
    }

    /// The case seen after each save: the save's start stops capture and looks for the adapter; meanwhile the game
    /// watch sees capture not running and asks too. One start, not two.
    #[test]
    fn a_start_asked_while_one_runs_does_not_start_capture_again() {
        let s = Arc::new(Starter::default());
        let c = Arc::new(Fake::default());
        c.running.store(true, Ordering::SeqCst);
        let (in_start, started) = channel();
        let (go, wait) = channel();
        s.changed();
        let save = {
            let (s, c) = (s.clone(), c.clone());
            std::thread::spawn(move || {
                s.start(&*c, || {
                    // Stopped, looking for the adapter.
                    c.running.store(false, Ordering::SeqCst);
                    in_start.send(()).unwrap();
                    next(&wait, "go");
                    c.begin()
                })
            })
        };
        next(&started, "the save's start");
        // The game watch: capture is not running.
        assert!(!c.is_running());
        assert_eq!(s.start(&*c, || c.begin()), Ok(false), "left to the save's");
        go.send(()).unwrap();
        assert_eq!(save.join().unwrap(), Ok(true));
        assert_eq!(c.begins(), 1, "capture started once");
    }

    #[test]
    fn settings_changed_during_a_start_start_it_once_more_after() {
        let s = Arc::new(Starter::default());
        let c = Arc::new(Fake::default());
        let (in_start, started) = channel();
        let (go, wait) = channel();
        let first = {
            let (s, c) = (s.clone(), c.clone());
            std::thread::spawn(move || {
                let once = AtomicBool::new(false);
                s.start(&*c, || {
                    if !once.swap(true, Ordering::SeqCst) {
                        in_start.send(()).unwrap();
                        next(&wait, "go");
                    }
                    c.begin()
                })
            })
        };
        next(&started, "the first start");
        // A save while the first start looks for the adapter (with the settings it read before).
        assert!(s.after_save(true, false));
        assert_eq!(s.start(&*c, || c.begin()), Ok(false));
        go.send(()).unwrap();
        assert_eq!(first.join().unwrap(), Ok(true));
        assert_eq!(c.begins(), 2, "started again with the new settings");
    }

    #[test]
    fn nothing_is_started_while_capture_runs_with_the_settings_as_they_are() {
        let s = Starter::default();
        let c = Fake::default();
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 1);
        // The game watch, every 2 s.
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 1, "running as it is: not started again");
        s.changed();
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 2);
        // Capture ended (an error, the game closed): started again.
        c.running.store(false, Ordering::SeqCst);
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 3);
    }

    #[test]
    fn a_start_that_did_not_start_is_tried_again_next_time() {
        let s = Starter::default();
        let c = Fake::default();
        // No game traffic found yet.
        assert_eq!(s.start(&c, || Ok::<_, ()>(false)), Ok(false));
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 1);
        assert_eq!(
            s.start(&c, || Err("no adapter")),
            Ok(true),
            "running: not begun"
        );
        c.running.store(false, Ordering::SeqCst);
        assert_eq!(s.start(&c, || Err("no adapter")), Err("no adapter"));
    }

    /// A start that failed with capture still running (the adapter not found, say) did not start the settings
    /// asked: the next start tries again rather than take the capture running for one with them.
    #[test]
    fn a_start_that_failed_while_capture_ran_is_tried_again() {
        let s = Starter::default();
        let c = Fake::default();
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        s.changed();
        assert_eq!(s.start(&c, || Err("no adapter")), Err("no adapter"));
        assert!(c.is_running(), "the capture before goes on");
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 2, "started with the new settings");
    }

    /// `dev_replay`: another source, started even though capture runs with the settings as they are.
    #[test]
    fn a_restart_stops_and_starts_capture_running_as_it_is() {
        let s = Starter::default();
        let c = Fake::default();
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(s.restart(&c, || c.begin()), Ok(true));
        assert_eq!((c.stops.load(Ordering::SeqCst), c.begins()), (1, 2));
        // The source it started stays: the game watch does not start it again.
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 2);
    }

    /// `dev_replay` while the game watch's start looks for the adapter: that start ends with capture running the
    /// source before, so the replay asked meanwhile is started after it.
    #[test]
    fn a_restart_asked_during_a_start_starts_after_it() {
        let s = Arc::new(Starter::default());
        let c = Arc::new(Fake::default());
        let (in_start, started) = channel();
        let (go, wait) = channel();
        let watch = {
            let (s, c) = (s.clone(), c.clone());
            std::thread::spawn(move || {
                let once = AtomicBool::new(false);
                s.start(&*c, || {
                    if !once.swap(true, Ordering::SeqCst) {
                        in_start.send(()).unwrap();
                        next(&wait, "go");
                    }
                    c.begin()
                })
            })
        };
        next(&started, "the watch's start");
        assert_eq!(
            s.restart(&*c, || c.begin()),
            Ok(false),
            "left to the start running"
        );
        go.send(()).unwrap();
        assert_eq!(watch.join().unwrap(), Ok(true));
        assert_eq!(c.begins(), 2, "the replay started after the watch's start");
    }

    /// Saving: only what capture uses starts it again; anything else leaves it running (`change_config`).
    #[test]
    fn a_save_starts_capture_again_only_for_what_it_uses() {
        let s = Starter::default();
        let c = Fake::default();
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        // A notification setting, say, while live.
        assert!(!s.after_save(false, true));
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 1, "capture goes on");
        // The port.
        assert!(s.after_save(true, true));
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 2, "started again, once");
        assert_eq!(s.start(&c, || c.begin()), Ok(true));
        assert_eq!(c.begins(), 2);
        // Not live (waiting for the game): any save tries a start.
        assert!(s.after_save(false, false));
    }
}
