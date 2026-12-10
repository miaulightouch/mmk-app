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

impl Starter {
    /// The settings capture uses changed: the next start starts it again even if it runs.
    pub fn changed(&self) {
        *self.generation.lock() += 1;
    }

    /// Start capture with `start` (true: started), unless it runs with the settings as they are (`running`); while
    /// another caller's start runs, leave it to that caller to run it once more after its own.
    pub fn run<R>(
        &self,
        running: impl Fn() -> bool,
        mut start: impl FnMut() -> (bool, R),
    ) -> Asked<R> {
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

    /// The case seen after each save: the save's start stops capture and looks for the adapter; meanwhile the game
    /// watch sees capture not running and asks too. One start, not two.
    #[test]
    fn a_start_asked_while_one_runs_does_not_start_capture_again() {
        let s = Arc::new(Starter::default());
        let running = Arc::new(AtomicBool::new(true));
        let starts = Arc::new(AtomicUsize::new(0));
        let (in_start, go) = (
            Arc::new(std::sync::Barrier::new(2)),
            Arc::new(std::sync::Barrier::new(2)),
        );
        s.changed();
        let save = {
            let (s, running, starts, in_start, go) = (
                s.clone(),
                running.clone(),
                starts.clone(),
                in_start.clone(),
                go.clone(),
            );
            std::thread::spawn(move || {
                s.run(
                    || running.load(Ordering::SeqCst),
                    || {
                        // Stopped, looking for the adapter.
                        running.store(false, Ordering::SeqCst);
                        in_start.wait();
                        go.wait();
                        starts.fetch_add(1, Ordering::SeqCst);
                        running.store(true, Ordering::SeqCst);
                        (true, ())
                    },
                )
            })
        };
        in_start.wait();
        // The game watch: capture is not running.
        assert!(!running.load(Ordering::SeqCst));
        let watch = s.run(
            || running.load(Ordering::SeqCst),
            || {
                starts.fetch_add(1, Ordering::SeqCst);
                (true, ())
            },
        );
        assert_eq!(watch, Asked::Queued);
        go.wait();
        assert_eq!(save.join().unwrap(), Asked::Ran(()));
        assert_eq!(starts.load(Ordering::SeqCst), 1, "capture started once");
    }

    #[test]
    fn settings_changed_during_a_start_start_it_once_more_after() {
        let s = Arc::new(Starter::default());
        let running = Arc::new(AtomicBool::new(false));
        let starts = Arc::new(AtomicUsize::new(0));
        let (in_start, go) = (
            Arc::new(std::sync::Barrier::new(2)),
            Arc::new(std::sync::Barrier::new(2)),
        );
        let first = {
            let (s, running, starts, in_start, go) = (
                s.clone(),
                running.clone(),
                starts.clone(),
                in_start.clone(),
                go.clone(),
            );
            std::thread::spawn(move || {
                let once = AtomicBool::new(false);
                s.run(
                    || running.load(Ordering::SeqCst),
                    || {
                        if !once.swap(true, Ordering::SeqCst) {
                            in_start.wait();
                            go.wait();
                        }
                        starts.fetch_add(1, Ordering::SeqCst);
                        running.store(true, Ordering::SeqCst);
                        (true, starts.load(Ordering::SeqCst))
                    },
                )
            })
        };
        in_start.wait();
        // A save while the first start looks for the adapter (with the settings it read before).
        s.changed();
        assert_eq!(
            s.run(|| running.load(Ordering::SeqCst), || (true, 0)),
            Asked::Queued
        );
        go.wait();
        assert_eq!(
            first.join().unwrap(),
            Asked::Ran(2),
            "started again with the new settings"
        );
        assert_eq!(starts.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn nothing_is_started_while_capture_runs_with_the_settings_as_they_are() {
        let s = Starter::default();
        assert_eq!(s.run(|| false, || (true, 1)), Asked::Ran(1));
        assert_eq!(s.run(|| true, || (true, 2)), Asked::Current);
        s.changed();
        assert_eq!(s.run(|| true, || (true, 3)), Asked::Ran(3));
        // Capture ended (an error, the game closed): started again.
        assert_eq!(s.run(|| false, || (true, 4)), Asked::Ran(4));
    }

    #[test]
    fn a_start_that_did_not_start_is_tried_again_next_time() {
        let s = Starter::default();
        // No game traffic found yet.
        assert_eq!(s.run(|| false, || (false, ())), Asked::Ran(()));
        assert_eq!(s.run(|| false, || (true, ())), Asked::Ran(()));
    }
}
