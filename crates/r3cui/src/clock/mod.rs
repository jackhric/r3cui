//! The time r3cui shows. The zone and the 12- or 24-hour clock are the remote's own settings, which the core keeps, so
//! its other screens agree. How far the system clock is off is r3cui's: an NTP server says, or the user sets the time
//! by hand. r3cui runs unprivileged and cannot set the system clock, so it corrects the time it shows and nothing else.

pub(crate) mod ntp;
pub(crate) mod zones;

use chrono::{DateTime, FixedOffset, Local, Timelike, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{LazyLock, RwLock, RwLockReadGuard};
use std::time::{Duration, Instant};

pub(crate) const FILE: &str = "clock.json";
pub(crate) const DEFAULT_SERVER: &str = "pool.ntp.org";
const SYNC_EVERY: Duration = Duration::from_secs(60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(5 * 60);

/// What r3cui keeps of the clock, in `clock.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Saved {
    /// The time comes from `server`; otherwise it is the system clock moved by `offset_secs`.
    pub auto: bool,
    pub server: String,
    pub offset_secs: i64,
}

impl Default for Saved {
    fn default() -> Self {
        Self { auto: true, server: DEFAULT_SERVER.to_string(), offset_secs: 0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sync {
    Asking,
    Synced,
    Failed,
}

/// A change from the Time pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    ToggleH24,
    /// A city, by its region and row in `State::regions`.
    Zone { region: usize, row: usize },
    ToggleAuto,
    Server(String),
    /// Moves the time set by hand on by this many minutes, back when negative.
    Adjust(i64),
}

/// What the core is to be told after an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tell {
    Nothing,
    Zone(String),
    H24(bool),
}

pub(crate) struct State {
    pub saved: Saved,
    /// The remote's zone; until the core says, the system's.
    pub zone: Option<Tz>,
    pub h24: bool,
    pub regions: Vec<zones::Region>,
    pub sync: Sync,
    ntp_offset_ms: i64,
    next_sync: Option<Instant>,
    asking: bool,
}

impl State {
    fn new(saved: Saved) -> Self {
        Self { saved, zone: system_zone(), h24: true, regions: zones::group(zones::builtin()), sync: Sync::Asking, ntp_offset_ms: 0, next_sync: None, asking: false }
    }

    fn offset_ms(&self) -> i64 {
        if self.saved.auto { self.ntp_offset_ms } else { self.saved.offset_secs * 1000 }
    }

    /// The time to show when the system clock says `utc`.
    pub(crate) fn at(&self, utc: DateTime<Utc>) -> DateTime<FixedOffset> {
        let t = utc + chrono::Duration::milliseconds(self.offset_ms());
        match self.zone {
            Some(zone) => t.with_timezone(&zone).fixed_offset(),
            None => t.with_timezone(&Local).fixed_offset(),
        }
    }

    /// The server to ask now, if it is time to; asking again waits for its answer.
    pub(crate) fn due(&mut self, now: Instant) -> Option<String> {
        if !self.saved.auto || self.asking || self.next_sync.is_some_and(|at| now < at) {
            return None;
        }
        self.asking = true;
        Some(self.saved.server.clone())
    }

    /// What `server` answered. An answer from a server since replaced is dropped, and the new one asked.
    pub(crate) fn synced(&mut self, server: &str, answer: Result<i64, String>, now: Instant) {
        self.asking = false;
        if server != self.saved.server {
            return;
        }
        match answer {
            Ok(offset) => {
                self.ntp_offset_ms = offset;
                self.sync = Sync::Synced;
                self.next_sync = Some(now + SYNC_EVERY);
            }
            Err(e) => {
                tracing::warn!("time from {server}: {e}");
                self.sync = Sync::Failed;
                self.next_sync = Some(now + RETRY_AFTER);
            }
        }
    }

    fn resync(&mut self) {
        self.sync = Sync::Asking;
        self.next_sync = None;
    }

    /// The core's localization settings: an empty or unknown zone keeps the one r3cui has.
    pub(crate) fn localized(&mut self, zone: &str, h24: Option<bool>) {
        if let Ok(tz) = zone.parse::<Tz>() {
            self.zone = Some(tz);
        }
        if let Some(h24) = h24 {
            self.h24 = h24;
        }
    }

    /// The core's own list of zones; one r3cui can show none of is passed over.
    pub(crate) fn zones_named(&mut self, names: Vec<String>) {
        let regions = zones::group(names);
        if !regions.is_empty() {
            self.regions = regions;
        }
    }

    pub(crate) fn act(&mut self, action: Action, utc: DateTime<Utc>) -> Tell {
        match action {
            Action::ToggleH24 => {
                self.h24 = !self.h24;
                Tell::H24(self.h24)
            }
            Action::Zone { region, row } => match self.regions.get(region).and_then(|r| r.zones.get(row)) {
                Some(zone) => {
                    self.zone = Some(zone.tz);
                    Tell::Zone(zone.name.clone())
                }
                None => Tell::Nothing,
            },
            Action::ToggleAuto => {
                // Set by hand from where the time server had it, so turning it off moves nothing.
                if self.saved.auto {
                    self.saved.offset_secs = self.ntp_offset_ms / 1000;
                } else {
                    self.resync();
                }
                self.saved.auto = !self.saved.auto;
                Tell::Nothing
            }
            Action::Server(server) => {
                let server = server.trim();
                self.saved.server = if server.is_empty() { DEFAULT_SERVER.to_string() } else { server.to_string() };
                self.resync();
                Tell::Nothing
            }
            Action::Adjust(minutes) => {
                // A time set by hand starts on the minute.
                let seconds = i64::from(self.at(utc).second());
                self.saved.offset_secs += minutes * 60 - seconds;
                Tell::Nothing
            }
        }
    }
}

/// This machine's zone, from `TZ` or what `/etc/localtime` links to, until the core names the remote's.
fn system_zone() -> Option<Tz> {
    let named = std::env::var("TZ").ok().map(|tz| tz.trim_start_matches(':').to_string());
    let linked = || std::fs::read_link("/etc/localtime").ok()?.to_str()?.split_once("zoneinfo/").map(|(_, name)| name.to_string());
    named.or_else(linked)?.parse().ok()
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| RwLock::new(State::new(Saved::default())));

pub(crate) fn state() -> RwLockReadGuard<'static, State> {
    STATE.read().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn change<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(&mut STATE.write().unwrap_or_else(|e| e.into_inner()))
}

/// The time to show now.
pub(crate) fn now() -> DateTime<FixedOffset> {
    state().at(Utc::now())
}

/// `9:41 PM` or `21:41`.
pub(crate) fn time(t: &DateTime<FixedOffset>, h24: bool) -> String {
    t.format(if h24 { "%H:%M" } else { "%-I:%M %p" }).to_string()
}

/// The navbar's: `9:41` or `21:41`, with no room for the half of the day.
pub(crate) fn short(t: &DateTime<FixedOffset>, h24: bool) -> String {
    t.format(if h24 { "%H:%M" } else { "%-I:%M" }).to_string()
}

/// What was saved in `dir`, or the defaults. A file that does not parse is said so and passed over.
pub(crate) fn load(dir: &Path) {
    let path = dir.join(FILE);
    let saved = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("{}: {e}", path.display());
            Saved::default()
        }),
        Err(_) => Saved::default(),
    };
    change(|c| c.saved = saved);
}

/// Written beside and renamed over, so a power loss leaves the old file or the new one.
pub(crate) fn save(dir: &Path) -> std::io::Result<()> {
    let saved = state().saved.clone();
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(&saved)?)?;
    std::fs::rename(tmp, dir.join(FILE))
}

/// r3cui's data was wiped: the clock is as it comes. The zone and the 12- or 24-hour clock are the core's and stay.
pub(crate) fn forget() {
    change(|c| {
        c.saved = Saved::default();
        c.resync();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn noon() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 30).unwrap()
    }

    fn copenhagen() -> State {
        let mut s = State::new(Saved::default());
        s.localized("Europe/Copenhagen", Some(false));
        s
    }

    #[test]
    fn the_time_is_the_zones_and_the_servers() {
        let mut s = copenhagen();
        assert_eq!(time(&s.at(noon()), s.h24), "2:00 PM");
        assert_eq!(short(&s.at(noon()), s.h24), "2:00");
        let now = Instant::now();
        assert_eq!(s.due(now), Some(DEFAULT_SERVER.to_string()));
        assert_eq!(s.due(now), None, "one question at a time");
        s.synced(DEFAULT_SERVER, Ok(90_000), now);
        assert_eq!((time(&s.at(noon()), true), s.sync), ("14:02".to_string(), Sync::Synced));
        assert_eq!(s.due(now + SYNC_EVERY / 2), None);
        assert!(s.due(now + SYNC_EVERY).is_some());
    }

    #[test]
    fn a_failed_server_is_asked_again_sooner_and_a_replaced_ones_answer_is_dropped() {
        let mut s = copenhagen();
        let now = Instant::now();
        s.due(now);
        s.synced(DEFAULT_SERVER, Err("no answer".into()), now);
        assert_eq!(s.sync, Sync::Failed);
        assert!(s.due(now + RETRY_AFTER).is_some());
        s.act(Action::Server("time.example".into()), noon());
        s.synced(DEFAULT_SERVER, Ok(5_000), now);
        assert_eq!((s.sync, s.offset_ms()), (Sync::Asking, 0));
        assert_eq!(s.due(now), Some("time.example".into()));
        s.act(Action::Server("  ".into()), noon());
        assert_eq!(s.saved.server, DEFAULT_SERVER, "an empty server is the default");
    }

    #[test]
    fn turning_the_server_off_keeps_its_time_and_hand_steps_start_on_the_minute() {
        let mut s = copenhagen();
        let now = Instant::now();
        s.due(now);
        s.synced(DEFAULT_SERVER, Ok(120_000), now);
        s.act(Action::ToggleAuto, noon());
        assert_eq!(time(&s.at(noon()), true), "14:02");
        assert_eq!(s.due(now + SYNC_EVERY), None, "nothing is asked while the time is set by hand");
        s.act(Action::Adjust(-60), noon());
        s.act(Action::Adjust(5), noon());
        assert_eq!(s.at(noon()).format("%H:%M:%S").to_string(), "13:07:00");
        s.act(Action::ToggleAuto, noon());
        assert_eq!((time(&s.at(noon()), true), s.due(now).is_some()), ("14:02".to_string(), true));
    }

    #[test]
    fn the_core_names_the_zone_and_the_format() {
        let mut s = copenhagen();
        assert_eq!(s.act(Action::ToggleH24, noon()), Tell::H24(true));
        s.localized("", None);
        assert_eq!((s.zone, s.h24), (Some(chrono_tz::Europe::Copenhagen), true), "nothing said, nothing changed");
        let (r, z) = zones::find(&s.regions, "Asia/Tokyo").unwrap();
        assert_eq!(s.act(Action::Zone { region: r, row: z }, noon()), Tell::Zone("Asia/Tokyo".into()));
        assert_eq!(time(&s.at(noon()), true), "21:00");
        assert_eq!(s.act(Action::Zone { region: 99, row: 0 }, noon()), Tell::Nothing);
    }

    #[test]
    fn saved_settings_come_back_and_missing_ones_take_the_defaults() {
        let saved = Saved { auto: false, server: "time.example".into(), offset_secs: -42 };
        let text = serde_json::to_string(&saved).unwrap();
        assert_eq!(serde_json::from_str::<Saved>(&text).unwrap(), saved);
        assert_eq!(serde_json::from_str::<Saved>("{}").unwrap(), Saved::default());
    }
}
