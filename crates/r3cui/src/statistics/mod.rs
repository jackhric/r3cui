//! Anonymous usage statistics, off unless the user turns them on (the tour's Statistics page, or Menu → Statistics):
//! that this remote is in use, once a day, with r3cui's version, and a few kinds of failure. `event` says what may be
//! sent, `gate` when, `consent` whether; `umami` is the one file that knows the server.
//!
//! Only the remote's own build sends, and never the demo. `R3CUI_STATISTICS_TEST_ENDPOINT`, a loopback address, sends
//! to a stand-in server instead, from any build, for trying it out.

mod consent;
mod event;
mod gate;
mod umami;

pub(crate) use consent::FILE;
pub(crate) use event::Problem;

use consent::Consent;
use event::Event;
use gate::Gate;
use std::path::PathBuf;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const TEST_ENDPOINT: &str = "R3CUI_STATISTICS_TEST_ENDPOINT";
const LOOPBACK: [&str; 3] = ["http://127.0.0.1:", "http://localhost:", "http://[::1]:"];
/// What waits to be sent; more is dropped, never queued.
const OUTBOX: usize = 4;
/// 2026-01-01: a clock before it has not been set yet, and its day would be wrong.
const EARLIEST_DAY: i64 = 20_454;
const SECONDS_PER_DAY: u64 = 86_400;
/// The install ID as the log shows it: the logs can be shared by a public link (System → share logs).
pub(crate) const LOGGED_ID: &str = "<install ID>";
/// The side, in pixels, of the privacy notice's code on the tour page and Menu → Statistics: `Layout.qr`, as the
/// app's other codes are.
pub(crate) const NOTICE_QR: u32 = 176;

/// A statistics server: the request body for an event, and sending it.
pub(crate) trait Backend: Send + 'static {
    /// `install` is this install's random id.
    fn body(&self, event: &Event, install: &str) -> String;
    fn post(&self, body: &str) -> Result<(), String>;
}

struct Statistics {
    /// Where the choice is kept; none in the demo, which keeps nothing.
    dir: Option<PathBuf>,
    version: &'static str,
    known: Vec<&'static str>,
    state: Mutex<State>,
    /// None when this build or run does not send.
    outbox: Option<SyncSender<Job>>,
}

struct State {
    consent: Option<Consent>,
    gate: Gate,
}

struct Job {
    event: Event,
    install: String,
    /// For `active`: the day it counts for once it has gone.
    day: Option<i64>,
}

static STATISTICS: OnceLock<Arc<Statistics>> = OnceLock::new();

/// Where events go in this run, if anywhere.
fn endpoint(device: bool, demo: bool, forced: Option<String>) -> Option<String> {
    match forced {
        Some(url) if LOOPBACK.iter().any(|l| url.starts_with(l)) => Some(url),
        Some(_) => {
            tracing::warn!("{TEST_ENDPOINT} must be a loopback http address: nothing is sent");
            None
        }
        None if device && !demo => Some(umami::ENDPOINT.to_string()),
        None => None,
    }
}

/// At launch: reads the choice from `dir` (the demo's is always no) and, where this run sends, starts the sender.
pub(crate) fn start(dir: PathBuf, demo: bool, known: Vec<&'static str>) {
    let to = endpoint(cfg!(feature = "device"), demo, std::env::var(TEST_ENDPOINT).ok());
    let (stats, jobs) = Statistics::new((!demo).then_some(dir), env!("R3CUI_VERSION"), known, to.is_some());
    if STATISTICS.set(stats.clone()).is_err() {
        return;
    }
    if let Some(endpoint) = to {
        tracing::info!("statistics go to {endpoint} when turned on");
        let backend = umami::Umami { endpoint };
        std::thread::Builder::new()
            .name("statistics".into())
            .spawn(move || {
                for job in jobs {
                    stats.deliver(&backend, job);
                }
            })
            .map_err(|e| tracing::warn!("statistics: {e}"))
            .ok();
    }
}

impl Statistics {
    fn new(dir: Option<PathBuf>, version: &'static str, known: Vec<&'static str>, sends: bool) -> (Arc<Self>, Receiver<Job>) {
        let consent = dir.as_deref().and_then(Consent::load);
        let gate = Gate::new(consent.as_ref().and_then(|c| c.active_day));
        let (outbox, jobs) = sync_channel::<Job>(OUTBOX);
        let stats = Self { dir, version, known, state: Mutex::new(State { consent, gate }), outbox: sends.then_some(outbox) };
        (Arc::new(stats), jobs)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn enabled(&self) -> bool {
        self.state().consent.is_some()
    }

    fn choose(&self, on: bool) {
        let mut state = self.state();
        if on == state.consent.is_some() {
            return;
        }
        state.gate = Gate::default();
        state.consent = if on { Consent::new().map_err(|e| tracing::warn!("statistics: {e}")).ok() } else { None };
        let Some(dir) = &self.dir else { return };
        let kept = match &state.consent {
            Some(c) => c.save(dir),
            None => Consent::forget(dir),
        };
        if let Err(e) = kept {
            tracing::warn!("statistics: {e}");
        }
    }

    fn forget(&self) {
        let mut state = self.state();
        state.consent = None;
        state.gate = Gate::default();
    }

    fn tick(&self, now: Instant, day: i64, awake: bool, online: bool, down: &[String]) {
        let lasting = {
            let mut state = self.state();
            if state.consent.is_none() {
                return;
            }
            if state.gate.active_due(now, day, awake, online) {
                self.post(&state, Event::active(self.version), Some(day));
            }
            let down: Vec<&'static str> = if awake && online { down.iter().filter_map(|k| self.known.iter().find(|&&id| id == k).copied()).collect() } else { vec![] };
            state.gate.drivers(now, &down)
        };
        for kind in lasting {
            self.error(day, Problem::DriverDown, Some(kind));
        }
    }

    fn core(&self, now: Instant, day: i64, up: bool) {
        let lasting = self.state().gate.core(now, up);
        if lasting {
            self.error(day, Problem::CoreUnreachable, None);
        }
    }

    fn error(&self, day: i64, problem: Problem, integration: Option<&str>) {
        let event = Event::error(self.version, problem, integration, &self.known);
        let mut state = self.state();
        if state.consent.is_some() && state.gate.error_due(day, problem, event.integration) {
            self.post(&state, event, None);
        }
    }

    fn post(&self, state: &State, event: Event, day: Option<i64>) {
        let (Some(outbox), Some(consent)) = (&self.outbox, &state.consent) else { return };
        match outbox.try_send(Job { event, install: consent.id.clone(), day }) {
            Ok(()) | Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => tracing::debug!("statistics: the sender has stopped"),
        }
    }

    /// On the sender's thread. What went is logged, with the id left out.
    fn deliver(&self, backend: &dyn Backend, job: Job) {
        let shown = backend.body(&job.event, LOGGED_ID);
        match backend.post(&backend.body(&job.event, &job.install)) {
            Ok(()) => {
                tracing::info!("statistics sent: {shown}");
                if let Some(day) = job.day {
                    self.active_sent(&job.install, day);
                }
            }
            Err(e) => tracing::debug!("statistics not sent ({e}): {shown}"),
        }
    }

    fn active_sent(&self, install: &str, day: i64) {
        let mut state = self.state();
        state.gate.active_sent(day);
        // Turned off, or off and on again, while it was going: nothing to keep.
        let Some(consent) = state.consent.as_mut().filter(|c| c.id == install) else { return };
        consent.active_day = Some(day);
        if let Some(dir) = &self.dir {
            if let Err(e) = consent.save(dir) {
                tracing::warn!("statistics: {e}");
            }
        }
    }
}

fn with<T: Default>(f: impl FnOnce(&Statistics) -> T) -> T {
    STATISTICS.get().map(|s| f(s)).unwrap_or_default()
}

/// Days since 1970 by the clock, once the clock has been set.
fn today() -> Option<i64> {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some((secs / SECONDS_PER_DAY) as i64).filter(|&d| d >= EARLIEST_DAY)
}

pub(crate) fn enabled() -> bool {
    with(Statistics::enabled)
}

/// The user's choice. A yes makes a new id; a no deletes it.
pub(crate) fn choose(on: bool) {
    with(|s| s.choose(on));
}

/// After a reset has wiped the data folder: statistics are off again.
pub(crate) fn forget() {
    with(Statistics::forget);
}

/// Every second of the session: `active` when it is due, and the integrations in use that are down (their type ids).
pub(crate) fn tick(awake: bool, online: bool, down: &[String]) {
    let Some(day) = today() else { return };
    with(|s| s.tick(Instant::now(), day, awake, online, down));
}

/// Whether the core answered; reported once it has not for a while.
pub(crate) fn core(up: bool) {
    let Some(day) = today() else { return };
    with(|s| s.core(Instant::now(), day, up));
}

pub(crate) fn failed(problem: Problem) {
    let Some(day) = today() else { return };
    with(|s| s.error(day, problem, None));
}

#[cfg(test)]
mod tests;
