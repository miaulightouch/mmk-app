use std::time::Duration;

pub struct Backoff {
    base: Duration,
    cap: Duration,
    healthy_reset: Duration,
    attempt: u32,
}

impl Backoff {
    pub fn new(base: Duration, cap: Duration, healthy_reset: Duration) -> Self {
        Self {
            base,
            cap,
            healthy_reset,
            attempt: 0,
        }
    }
    /// The wait before the next restart: base, then doubling, up to the cap.
    pub fn next_delay(&mut self) -> Duration {
        let factor = 1u32.checked_shl(self.attempt).unwrap_or(u32::MAX);
        self.attempt = self.attempt.saturating_add(1);
        self.base.saturating_mul(factor).min(self.cap)
    }

    /// Records how long the last run stayed healthy; a long run resets.
    pub fn ran_for(&mut self, d: Duration) {
        if d >= self.healthy_reset {
            self.attempt = 0;
        }
    }
    pub fn attempt(&self) -> u32 {
        self.attempt
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new(
            Duration::from_millis(500),
            Duration::from_secs(30),
            Duration::from_secs(60),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn doubles_up_to_the_cap() {
        let mut b = Backoff::default();
        let got: Vec<_> = (0..8).map(|_| b.next_delay()).collect();
        let want = [500, 1000, 2000, 4000, 8000, 16000, 30000, 30000].map(ms);
        assert_eq!(got, want);
        assert_eq!(b.attempt(), 8);
    }

    #[test]
    fn many_attempts_do_not_overflow() {
        let mut b = Backoff::default();
        for _ in 0..200 {
            assert!(b.next_delay() <= Duration::from_secs(30));
        }
    }

    #[test]
    fn a_healthy_run_resets() {
        let mut b = Backoff::default();
        for _ in 0..4 {
            b.next_delay();
        }
        b.ran_for(Duration::from_secs(60));
        assert_eq!(b.attempt(), 0);
        assert_eq!(b.next_delay(), ms(500));
    }

    #[test]
    fn a_short_run_does_not_reset() {
        let mut b = Backoff::default();
        for _ in 0..3 {
            b.next_delay();
        }
        b.ran_for(Duration::from_secs(59));
        assert_eq!(b.attempt(), 3);
        assert_eq!(b.next_delay(), ms(4000));
    }
}
