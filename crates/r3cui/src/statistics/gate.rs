//! When `active` may go: at most once a day, while the remote is in use. Pure: the time and the day are arguments.

use std::time::{Duration, Instant};

/// Awake and online this long before `active` is sent, so Wi-Fi has come back after a wake.
pub(crate) const SETTLE: Duration = Duration::from_secs(30);
/// After a send that failed, the next try waits this long.
pub(crate) const RETRY: Duration = Duration::from_secs(3600);

#[derive(Debug, Default)]
pub(crate) struct Gate {
    /// The day `active` last went, in days since 1970 (UTC).
    active_day: Option<i64>,
    tried: Option<Instant>,
    awake_since: Option<Instant>,
}

impl Gate {
    pub(crate) fn new(active_day: Option<i64>) -> Self {
        Self { active_day, ..Self::default() }
    }

    /// Whether `active` is to go now. A yes counts as a try, so a failed send is not tried again for `RETRY`.
    pub(crate) fn active_due(&mut self, now: Instant, today: i64, awake: bool, online: bool) -> bool {
        if !(awake && online) {
            self.awake_since = None;
            return false;
        }
        let since = *self.awake_since.get_or_insert(now);
        let due = now.duration_since(since) >= SETTLE && self.active_day != Some(today) && self.tried.is_none_or(|t| now.duration_since(t) >= RETRY);
        if due {
            self.tried = Some(now);
        }
        due
    }

    pub(crate) fn active_sent(&mut self, today: i64) {
        self.active_day = Some(today);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 20_500;

    #[test]
    fn active_goes_once_a_day_after_the_remote_has_settled() {
        let t = Instant::now();
        let mut g = Gate::new(None);
        assert!(!g.active_due(t, DAY, true, true), "just woken");
        assert!(!g.active_due(t + SETTLE, DAY, false, true), "asleep again");
        assert!(!g.active_due(t + SETTLE * 2, DAY, true, false), "offline");
        assert!(!g.active_due(t + SETTLE * 3, DAY, true, true), "settling starts over");
        assert!(g.active_due(t + SETTLE * 4, DAY, true, true));
        g.active_sent(DAY);
        assert!(!g.active_due(t + SETTLE * 5, DAY, true, true), "once a day");
        assert!(!g.active_due(t + SETTLE * 6, DAY + 1, true, true), "the next day waits out the last try");
        assert!(g.active_due(t + SETTLE * 4 + RETRY, DAY + 1, true, true));
    }

    #[test]
    fn a_failed_send_is_not_tried_again_for_an_hour() {
        let t = Instant::now();
        let mut g = Gate::new(Some(DAY - 1));
        g.active_due(t, DAY, true, true);
        assert!(g.active_due(t + SETTLE, DAY, true, true));
        for s in 1..60 {
            assert!(!g.active_due(t + SETTLE + Duration::from_secs(s * 60), DAY, true, true));
        }
        assert!(g.active_due(t + SETTLE + RETRY, DAY, true, true));
    }
}
