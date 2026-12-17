//! Credit-based backpressure between the forwarder and the front end.
//!
//! A Tauri channel never blocks, so a slow webview would otherwise let
//! forwarded bytes pile up without bound. The forwarder takes credit before
//! it hands an event to the sink; the front end gives credit back with
//! `core_ack` once it has applied the events. While more than `limit` bytes
//! are unacknowledged the forwarder waits, so the session's queue fills and
//! whole fact batches are dropped and counted, as designed.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};

/// Most forwarded bytes the front end may leave unacknowledged.
pub const CREDIT_BYTES: usize = 4 * 1024 * 1024;

struct State {
    unacked: usize,
    #[cfg(debug_assertions)]
    waits: u64,
    closed: bool,
    /// False while no page is subscribed: nobody can acknowledge, so the
    /// gate neither waits nor counts.
    listening: bool,
}

pub struct Credit {
    limit: usize,
    state: Mutex<State>,
    cv: Condvar,
    /// Facts discarded because no page was subscribed. The supervisor adds
    /// this to the session's own drops when it publishes `app_dropped`.
    discarded_facts: AtomicU64,
}

impl Credit {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            state: Mutex::new(State {
                unacked: 0,
                #[cfg(debug_assertions)]
                waits: 0,
                closed: false,
                listening: true,
            }),
            cv: Condvar::new(),
            discarded_facts: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn add_discarded_facts(&self, n: u64) {
        self.discarded_facts.fetch_add(n, Ordering::SeqCst);
    }

    pub fn discarded_facts(&self) -> u64 {
        self.discarded_facts.load(Ordering::SeqCst)
    }

    /// Waits while more than `limit` bytes are unacknowledged, then counts
    /// `bytes`. Returns at once once the gate is closed or `cancel` is set
    /// (the setter must call `wake` afterwards).
    pub fn acquire(&self, bytes: usize, cancel: &AtomicBool) {
        let mut s = self.lock();
        while s.listening && s.unacked > self.limit && !s.closed && !cancel.load(Ordering::SeqCst) {
            #[cfg(debug_assertions)]
            {
                s.waits += 1;
            }
            s = self.cv.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        if s.listening {
            s.unacked += bytes;
        }
    }

    /// The front end has applied `bytes` of forwarded events.
    pub fn ack(&self, bytes: usize) {
        let mut s = self.lock();
        s.unacked = s.unacked.saturating_sub(bytes);
        self.cv.notify_all();
    }

    /// Sets whether a page is subscribed. Either way the count starts again,
    /// and a waiter is released when the page goes away.
    pub fn set_listening(&self, listening: bool) {
        let mut s = self.lock();
        s.listening = listening;
        s.unacked = 0;
        self.cv.notify_all();
    }

    /// Releases every waiter for good; the gate never blocks again.
    pub fn close(&self) {
        self.lock().closed = true;
        self.cv.notify_all();
    }

    /// Wakes waiters so they re-check their cancel flag.
    pub fn wake(&self) {
        // Taking the lock orders the flag store before a waiter's next check.
        drop(self.lock());
        self.cv.notify_all();
    }

    #[cfg(debug_assertions)]
    pub fn waits(&self) -> u64 {
        self.lock().waits
    }

    #[cfg(test)]
    fn unacked(&self) -> usize {
        self.lock().unacked
    }
}

#[cfg(test)]
mod tests {
    use super::Credit;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    const SHORT: Duration = Duration::from_millis(150);
    const LONG: Duration = Duration::from_secs(5);

    /// Fills the gate above its limit, then starts an `acquire` on another
    /// thread. The returned receiver gets a message when that call returns.
    fn blocked(c: &Arc<Credit>, cancel: &Arc<AtomicBool>) -> mpsc::Receiver<()> {
        c.acquire(150, cancel);
        let (tx, rx) = mpsc::channel();
        let (c, cancel) = (c.clone(), cancel.clone());
        thread::spawn(move || {
            c.acquire(10, &cancel);
            let _ = tx.send(());
        });
        rx
    }

    #[test]
    fn passes_while_unacked_bytes_are_within_the_limit() {
        let c = Credit::new(100);
        let cancel = AtomicBool::new(false);
        c.acquire(60, &cancel);
        c.acquire(40, &cancel);
        assert_eq!(c.unacked(), 100);
    }

    #[test]
    fn blocks_above_the_limit_until_an_ack_releases_it() {
        let c = Arc::new(Credit::new(100));
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = blocked(&c, &cancel);
        assert!(rx.recv_timeout(SHORT).is_err(), "must wait above the limit");
        #[cfg(debug_assertions)]
        assert!(c.waits() > 0);
        c.ack(60);
        rx.recv_timeout(LONG).expect("an ack releases the waiter");
        assert_eq!(c.unacked(), 100);
    }

    #[test]
    fn a_small_ack_that_stays_above_the_limit_does_not_release() {
        let c = Arc::new(Credit::new(100));
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = blocked(&c, &cancel);
        c.ack(10);
        assert!(rx.recv_timeout(SHORT).is_err());
        c.ack(40);
        rx.recv_timeout(LONG)
            .expect("released once under the limit");
    }

    #[test]
    fn a_new_subscription_releases_the_waiter_and_clears_the_count() {
        let c = Arc::new(Credit::new(100));
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = blocked(&c, &cancel);
        c.set_listening(true);
        rx.recv_timeout(LONG)
            .expect("a new page releases the waiter");
        assert_eq!(c.unacked(), 10);
    }

    #[test]
    fn close_releases_the_waiter_and_later_calls_never_wait() {
        let c = Arc::new(Credit::new(100));
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = blocked(&c, &cancel);
        c.close();
        rx.recv_timeout(LONG).expect("close releases the waiter");
        c.acquire(1_000_000, &cancel);
    }

    #[test]
    fn a_cancelled_session_is_released_by_wake() {
        let c = Arc::new(Credit::new(100));
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = blocked(&c, &cancel);
        assert!(rx.recv_timeout(SHORT).is_err());
        cancel.store(true, Ordering::SeqCst);
        c.wake();
        rx.recv_timeout(LONG)
            .expect("wake releases a cancelled waiter");
    }

    #[test]
    fn with_no_subscriber_the_gate_passes_and_counts_nothing() {
        let c = Credit::new(100);
        c.set_listening(false);
        let cancel = AtomicBool::new(false);
        c.acquire(1_000, &cancel);
        c.acquire(1_000, &cancel);
        assert_eq!(c.unacked(), 0);
    }

    #[test]
    fn losing_the_subscriber_releases_a_waiter() {
        let c = Arc::new(Credit::new(100));
        let cancel = Arc::new(AtomicBool::new(false));
        let rx = blocked(&c, &cancel);
        c.set_listening(false);
        rx.recv_timeout(LONG).expect("released");
    }

    #[test]
    fn an_ack_larger_than_the_count_does_not_underflow() {
        let c = Credit::new(100);
        c.ack(500);
        assert_eq!(c.unacked(), 0);
    }
}
