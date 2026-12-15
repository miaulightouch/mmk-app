//! Detects steps of the system clock and keeps a clock that cannot step.
//!
//! The system clock can be set forwards or backwards at any time, while
//! `Instant` cannot. A step shows as a difference between how far the two
//! moved between two observations. Latencies computed from stamps that
//! straddle a step are wrong, so the reader flags them.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Largest disagreement between the two clocks that is still jitter.
const STEP_THRESHOLD_NS: i128 = Duration::from_millis(50).as_nanos() as i128;

/// Observes pairs of (system time, `Instant`).
#[derive(Debug)]
pub struct ClockStep {
    last: Option<(i64, Instant)>,
    steps: u64,
    /// System time of the latest detection; stamps older than this belong to
    /// the timeline before the step.
    boundary: i64,
    detected_now: bool,
}

impl Default for ClockStep {
    fn default() -> Self {
        Self::new()
    }
}

impl ClockStep {
    pub fn new() -> Self {
        Self {
            last: None,
            steps: 0,
            boundary: i64::MIN,
            detected_now: false,
        }
    }

    /// Records one observation; true if the system clock stepped since the
    /// previous one.
    pub fn observe(&mut self, unix_ns: i64, at: Instant) -> bool {
        let stepped = self.last.is_some_and(|(prev_unix, prev_at)| {
            let system = i128::from(unix_ns) - i128::from(prev_unix);
            let mono = at.saturating_duration_since(prev_at).as_nanos() as i128;
            (system - mono).abs() > STEP_THRESHOLD_NS
        });
        self.last = Some((unix_ns, at));
        self.detected_now = stepped;
        if stepped {
            self.steps += 1;
            self.boundary = unix_ns;
        }
        stepped
    }

    /// Steps detected so far.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// True if a latency sample (sent by the core at `sent_unix_ns`, received
    /// at `received_unix_ns`) cannot be trusted: it was received in the
    /// observation that found a step, was sent before the latest step was
    /// found, or was sent after it was received. A batch the core did not
    /// stamp (`sent_unix_ns <= 0`) has no sample.
    pub fn suspect(&self, sent_unix_ns: i64, received_unix_ns: i64) -> bool {
        self.detected_now
            || (sent_unix_ns > 0
                && (sent_unix_ns < self.boundary || sent_unix_ns > received_unix_ns))
    }
}

static ORIGIN: OnceLock<Instant> = OnceLock::new();

/// Nanoseconds on a clock that only moves forward, counted from the first
/// call anywhere in the app. For durations, never for a time of day.
pub fn mono_ns() -> i64 {
    ORIGIN.get_or_init(Instant::now).elapsed().as_nanos() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: i64 = 1_000_000_000;

    /// Observations a second apart on both clocks, then one with the system
    /// clock moved by `step_ns`.
    fn after_step(step_ns: i64) -> (ClockStep, bool) {
        let t0 = Instant::now();
        let mut c = ClockStep::new();
        let base = 1_700_000_000 * SEC;
        assert!(!c.observe(base, t0));
        assert!(!c.observe(base + SEC, t0 + Duration::from_secs(1)));
        let hit = c.observe(base + 2 * SEC + step_ns, t0 + Duration::from_secs(2));
        (c, hit)
    }

    #[test]
    fn a_forward_step_is_detected() {
        let (c, hit) = after_step(5 * SEC);
        assert!(hit);
        assert_eq!(c.steps(), 1);
    }

    #[test]
    fn a_backward_step_is_detected() {
        let (c, hit) = after_step(-5 * SEC);
        assert!(hit);
        assert_eq!(c.steps(), 1);
    }

    #[test]
    fn jitter_below_the_threshold_is_not_a_step() {
        for jitter in [-49_000_000, -1, 0, 1, 49_000_000] {
            let (c, hit) = after_step(jitter);
            assert!(!hit, "jitter {jitter}");
            assert_eq!(c.steps(), 0);
        }
    }

    #[test]
    fn each_step_adds_one_and_a_quiet_observation_adds_none() {
        let t0 = Instant::now();
        let mut c = ClockStep::new();
        c.observe(100 * SEC, t0);
        assert!(c.observe(105 * SEC, t0 + Duration::from_secs(0)));
        assert!(!c.observe(106 * SEC, t0 + Duration::from_secs(1)));
        assert!(c.observe(96 * SEC, t0 + Duration::from_secs(2)));
        assert_eq!(c.steps(), 2);
    }

    #[test]
    fn samples_that_straddle_a_step_are_suspect() {
        // Forward step: a stamp from before it is older than the boundary.
        let (c, _) = after_step(5 * SEC);
        let received = 1_700_000_007 * SEC;
        assert!(
            c.suspect(1_700_000_001 * SEC, received),
            "the detecting read"
        );
        let mut c = c;
        c.observe(received + SEC, Instant::now() + Duration::from_secs(3));
        assert!(
            c.suspect(1_700_000_001 * SEC, received + SEC),
            "old timeline"
        );
        assert!(
            !c.suspect(received + SEC - 1_000_000, received + SEC),
            "new timeline"
        );
        // Backward step: an old stamp is later than the receive time.
        let (mut c, _) = after_step(-5 * SEC);
        let received = 1_699_999_998 * SEC;
        c.observe(received, Instant::now() + Duration::from_secs(3));
        assert!(c.suspect(1_700_000_003 * SEC, received), "old timeline");
        assert!(!c.suspect(received - 1_000_000, received), "new timeline");
    }

    #[test]
    fn an_unstamped_batch_has_no_sample_to_distrust() {
        let c = ClockStep::new();
        assert!(!c.suspect(0, 5));
    }

    #[test]
    fn mono_ns_does_not_go_backwards() {
        let a = mono_ns();
        let b = mono_ns();
        assert!(b >= a && a >= 0);
    }
}
