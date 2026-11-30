//! The boot logo is for the remote turning on, not for the UI restarting (an update, a crash) while it stays on.

use crate::view::idle::poke;
use crate::{AppWindow, Onboard, Sys};
use slint::ComponentHandle;
use std::path::Path;

/// When the remote last turned on as r3cui saw it at a launch, in seconds since 1970, kept in its data folder.
pub(crate) const LAST_BOOT: &str = "last-boot";
/// Two launches whose boot moments are this close are in the same boot: the clock is set a little after it starts.
const SAME_BOOT: u64 = 10;

/// Whether to show the logo at launch: always when asked for (`--boot`), and on the remote at the first launch since
/// it turned on.
pub(crate) fn splashes(asked: bool, dir: &Path) -> bool {
    asked || (cfg!(feature = "device") && booted_at().is_some_and(|booted| first_since_boot(dir, booted)))
}

/// How a launch opens: the tour carries the logo's moment itself, so the two are not shown one after the other.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opening {
    Plain,
    Splash,
    Intro,
}

impl Opening {
    pub(crate) fn of(logo: bool, tour: bool) -> Self {
        match (logo, tour) {
            (false, _) => Self::Plain,
            (true, false) => Self::Splash,
            (true, true) => Self::Intro,
        }
    }
}

/// Puts the logo up on a lit screen; it takes itself down. UI thread only.
pub(crate) fn play(app: &AppWindow) {
    wake(app);
    app.set_booting(true);
}

/// Has the tour open with its intro, which takes itself down. UI thread only.
pub(crate) fn play_intro(app: &AppWindow) {
    wake(app);
    app.global::<Onboard>().set_intro(true);
}

fn wake(app: &AppWindow) {
    // So that on the charger the remote does not go dark under the logo.
    poke();
    app.global::<Sys>().set_charge_card(false);
    app.global::<Sys>().set_resting(false);
    #[cfg(feature = "device")]
    crate::hardware::frames::kick();
}

/// When the remote turned on: the clock now, less the time since boot (asleep included). The kernel's own boot id
/// (`/proc/sys/kernel/random/boot_id`) is not there in the UI's sandbox on the remote.
fn booted_at() -> Option<u64> {
    use rustix::time::{clock_gettime, ClockId};
    let booted = u64::try_from(clock_gettime(ClockId::Realtime).tv_sec - clock_gettime(ClockId::Boottime).tv_sec).ok();
    if booted.is_none() {
        tracing::warn!("no boot logo: the clock is before the remote turned on");
    }
    booted
}

/// Whether the logo has had its launch since the remote turned on.
pub(crate) fn shown(dir: &Path) -> bool {
    booted_at().is_some_and(|booted| shown_in(dir, booted))
}

/// Off makes the next launch the first since the remote turned on, so the logo shows again.
pub(crate) fn set_shown(dir: &Path, on: bool) -> std::io::Result<()> {
    if on {
        let booted = booted_at().ok_or_else(|| std::io::Error::other("the clock is before the remote turned on"))?;
        return keep(dir, booted);
    }
    crate::app::session::forget(&dir.join(LAST_BOOT))
}

fn shown_in(dir: &Path, booted: u64) -> bool {
    std::fs::read_to_string(dir.join(LAST_BOOT)).ok().and_then(|last| last.trim().parse::<u64>().ok()).is_some_and(|last| last.abs_diff(booted) <= SAME_BOOT)
}

fn keep(dir: &Path, booted: u64) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(LAST_BOOT), booted.to_string())
}

fn first_since_boot(dir: &Path, booted: u64) -> bool {
    if shown_in(dir, booted) {
        return false;
    }
    if let Err(e) = keep(dir, booted) {
        tracing::warn!("could not keep which boot this is: {e}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_for_each_time_the_remote_turns_on() {
        let dir = std::env::temp_dir().join(format!("r3cui-boot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let booted = 1_800_000_000;
        assert!(first_since_boot(&dir, booted));
        assert!(!first_since_boot(&dir, booted));
        assert!(!first_since_boot(&dir, booted + SAME_BOOT), "the clock was set after the first launch");
        assert!(first_since_boot(&dir, booted + 60));
        std::fs::write(dir.join(LAST_BOOT), "an id from an older r3cui").unwrap();
        assert!(first_since_boot(&dir, booted + 60));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tour_takes_the_logo_into_its_own_opening() {
        assert_eq!(Opening::of(false, false), Opening::Plain);
        assert_eq!(Opening::of(false, true), Opening::Plain);
        assert_eq!(Opening::of(true, false), Opening::Splash);
        assert_eq!(Opening::of(true, true), Opening::Intro);
    }

    #[test]
    fn the_clocks_say_when_this_machine_turned_on() {
        let booted = booted_at().unwrap();
        assert!(booted > 1_600_000_000 && booted.abs_diff(booted_at().unwrap()) <= 1);
    }
}
