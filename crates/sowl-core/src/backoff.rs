use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackoffPolicy {
    pub base_secs: u64,
    pub max_secs: u64,
    pub max_retries: u32,
}

impl Default for BackoffPolicy {
    fn default() -> Self {
        Self {
            base_secs: 1,
            max_secs: 30,
            max_retries: 5,
        }
    }
}

impl BackoffPolicy {
    /// Returns the retry delay after `consecutive_failures` consecutive failures.
    ///
    /// With the default policy, failures 1..=5 schedule retries after
    /// 1, 2, 4, 8 and 16 seconds (capped at `max_secs`); failure 6 returns
    /// `None` and the supervisor enters its terminal `failed` state.
    pub fn next_delay(&self, consecutive_failures: u32) -> Option<Duration> {
        if consecutive_failures == 0 || consecutive_failures > self.max_retries {
            return None;
        }
        let shift = consecutive_failures.saturating_sub(1).min(20);
        let factor = 1u64 << shift;
        let secs = self.base_secs.saturating_mul(factor).min(self.max_secs);
        Some(Duration::from_secs(secs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exponential_backoff_and_cutoff() {
        let policy = BackoffPolicy::default();
        assert_eq!(policy.next_delay(1), Some(Duration::from_secs(1)));
        assert_eq!(policy.next_delay(2), Some(Duration::from_secs(2)));
        assert_eq!(policy.next_delay(3), Some(Duration::from_secs(4)));
        assert_eq!(policy.next_delay(4), Some(Duration::from_secs(8)));
        assert_eq!(policy.next_delay(5), Some(Duration::from_secs(16)));
        assert_eq!(policy.next_delay(6), None);
        assert_eq!(policy.next_delay(0), None);
    }

    #[test]
    fn cap_applies_to_large_base() {
        let policy = BackoffPolicy {
            base_secs: 20,
            max_secs: 30,
            max_retries: 10,
        };
        assert_eq!(policy.next_delay(2), Some(Duration::from_secs(30)));
    }
}
