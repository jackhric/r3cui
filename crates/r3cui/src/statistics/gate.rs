//! When an event may go: `active` at most once a day while the remote is in use, and each error at most once a day,
//! a few in all, and only once it has lasted. Pure: the time and the day are arguments.

use super::event::Problem;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Awake and online this long before `active` is sent, so Wi-Fi has come back after a wake.
pub(crate) const SETTLE: Duration = Duration::from_secs(30);
/// After a send that failed, the next try waits this long.
pub(crate) const RETRY: Duration = Duration::from_secs(3600);
/// An integration in use that is down this long is reported: a device that is only waking is not.
pub(crate) const DRIVER_GRACE: Duration = Duration::from_secs(300);
/// The core not answering this long is reported: a restart is not.
pub(crate) const CORE_GRACE: Duration = Duration::from_secs(120);
pub(crate) const ERRORS_PER_DAY: usize = 5;

#[derive(Debug, Default)]
pub(crate) struct Gate {
    /// The day `active` last went, in days since 1970 (UTC).
    active_day: Option<i64>,
    tried: Option<Instant>,
    awake_since: Option<Instant>,
    errors_day: i64,
    errors: HashSet<(Problem, Option<&'static str>)>,
    down_since: HashMap<&'static str, Instant>,
    core_down_since: Option<Instant>,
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

    /// Whether this error is to go: once a day for each problem (and integration), `ERRORS_PER_DAY` in all.
    pub(crate) fn error_due(&mut self, today: i64, problem: Problem, integration: Option<&'static str>) -> bool {
        if self.errors_day != today {
            self.errors_day = today;
            self.errors.clear();
        }
        self.errors.len() < ERRORS_PER_DAY && self.errors.insert((problem, integration))
    }

    /// The integrations in use that are down now: those that have been for `DRIVER_GRACE`.
    pub(crate) fn drivers(&mut self, now: Instant, down: &[&'static str]) -> Vec<&'static str> {
        self.down_since.retain(|kind, _| down.contains(kind));
        down.iter().filter(|&&kind| now.duration_since(*self.down_since.entry(kind).or_insert(now)) >= DRIVER_GRACE).copied().collect()
    }

    /// Whether the core, unanswering now, has been for `CORE_GRACE`.
    pub(crate) fn core(&mut self, now: Instant, up: bool) -> bool {
        if up {
            self.core_down_since = None;
            return false;
        }
        now.duration_since(*self.core_down_since.get_or_insert(now)) >= CORE_GRACE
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

    #[test]
    fn errors_go_once_a_day_each_and_a_few_in_all() {
        let mut g = Gate::default();
        assert!(g.error_due(DAY, Problem::UpdateFailed, None));
        assert!(!g.error_due(DAY, Problem::UpdateFailed, None));
        assert!(g.error_due(DAY, Problem::DriverDown, Some("kodi")));
        assert!(g.error_due(DAY, Problem::DriverDown, Some("homeassistant")));
        assert!(!g.error_due(DAY, Problem::DriverDown, Some("kodi")));
        assert!(g.error_due(DAY, Problem::CoreUnreachable, None));
        assert!(g.error_due(DAY, Problem::DriverDown, Some("androidtv")));
        assert!(!g.error_due(DAY, Problem::DriverDown, Some("appletv")), "five a day at most");
        assert!(g.error_due(DAY + 1, Problem::UpdateFailed, None));
    }

    #[test]
    fn a_flapping_connection_sends_one_error_a_day() {
        let t = Instant::now();
        let mut g = Gate::default();
        let mut sent = 0;
        for minute in 0..24 * 60 {
            let now = t + Duration::from_secs(minute * 60);
            let down: &[&'static str] = if minute % 7 < 6 { &["kodi"] } else { &[] };
            for kind in g.drivers(now, down) {
                sent += usize::from(g.error_due(DAY, Problem::DriverDown, Some(kind)));
            }
        }
        assert_eq!(sent, 1);
    }

    #[test]
    fn a_driver_or_the_core_is_reported_only_once_down_for_a_while() {
        let t = Instant::now();
        let mut g = Gate::default();
        assert!(g.drivers(t, &["kodi"]).is_empty());
        assert!(g.drivers(t + DRIVER_GRACE / 2, &["kodi"]).is_empty());
        assert_eq!(g.drivers(t + DRIVER_GRACE, &["kodi"]), ["kodi"]);
        assert!(g.drivers(t + DRIVER_GRACE * 2, &[]).is_empty());
        assert!(g.drivers(t + DRIVER_GRACE * 2, &["kodi"]).is_empty(), "back up starts it over");
        assert!(!g.core(t, false));
        assert!(!g.core(t + CORE_GRACE / 2, false));
        assert!(g.core(t + CORE_GRACE, false));
        assert!(!g.core(t + CORE_GRACE, true));
        assert!(!g.core(t + CORE_GRACE * 2, false));
    }
}
