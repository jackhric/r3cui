//! The first-run tour: when it is shown, that it has been seen, and where the touch strip goes while it is up. The
//! tour itself is `ui/pages/onboarding.slint`; the hard keys are taken in `app.slint` (see `Onboard.key`).

use crate::input::slider::Gesture;
use r3cui_sdk::api::Spec;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// What r3cui's data folder holds once the tour has been left, by either way out or by Skip.
pub(crate) const SEEN: &str = "onboarding-seen";

/// The demo's own integration: made up, so the tour does not show it.
#[cfg(feature = "demo")]
const DEMO_KIND: &str = "demo";

static ON_SCREEN: AtomicBool = AtomicBool::new(false);

/// No marker yet: this is a first run.
pub(crate) fn needed(dir: &Path) -> bool {
    !dir.join(SEEN).exists()
}

pub(crate) fn mark_seen(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(SEEN), b"")
}

/// The next launch is a first run again.
pub(crate) fn forget(dir: &Path) -> std::io::Result<()> {
    crate::app::session::forget(&dir.join(SEEN))
}

/// Whether to open the tour at launch: always when asked for (`--onboarding`), and on a first run. The demo is a
/// preview and keeps nothing, so it shows the tour only when asked.
pub(crate) fn starts(asked: bool, demo: bool, dir: &Path) -> bool {
    asked || (!demo && needed(dir))
}

pub(crate) fn set_on_screen(on: bool) {
    ON_SCREEN.store(on, Ordering::Relaxed);
}

pub(crate) fn on_screen() -> bool {
    ON_SCREEN.load(Ordering::Relaxed)
}

/// Where a touch of the strip goes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Strip {
    Volume,
    Tour,
}

/// The tour has the strip while it is up: it must not move the real volume or mute the real receiver.
pub(crate) fn strip_goes(on_screen: bool, _gesture: &Gesture) -> Strip {
    if on_screen { Strip::Tour } else { Strip::Volume }
}

/// The integrations to show, from the build's own list.
pub(crate) fn marks<'a>(specs: impl Iterator<Item = &'a Spec>) -> Vec<(String, &'a str)> {
    #[cfg(feature = "demo")]
    let specs = specs.filter(|s| s.id != DEMO_KIND);
    specs.map(|s| (s.title(), s.icon)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("r3cui-onboarding-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_first_run_shows_the_tour_until_it_is_seen() {
        let dir = temp("first");
        assert!(needed(&dir));
        assert!(starts(false, false, &dir));
        mark_seen(&dir).unwrap();
        assert!(!needed(&dir));
        assert!(!starts(false, false, &dir));
        forget(&dir).unwrap();
        forget(&dir).unwrap();
        assert!(needed(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn asking_shows_it_again_and_the_demo_only_shows_it_when_asked() {
        let dir = temp("asked");
        mark_seen(&dir).unwrap();
        assert!(starts(true, false, &dir));
        let fresh = temp("demo");
        assert!(!starts(false, true, &fresh));
        assert!(starts(true, true, &fresh));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_strip_belongs_to_the_tour_while_it_is_up() {
        assert_eq!(strip_goes(true, &Gesture::Steps(3)), Strip::Tour);
        assert_eq!(strip_goes(true, &Gesture::DoubleTap), Strip::Tour);
        assert_eq!(strip_goes(false, &Gesture::Steps(3)), Strip::Volume);
    }

    const APP: &str = include_str!("../../../ui/app.slint");
    const THEME: &str = include_str!("../../../ui/theme.slint");
    const HOLD: &str = include_str!("../../../ui/overlays/hold.slint");
    const HOLD_RING: &str = include_str!("../../../ui/widgets/hold-ring.slint");
    const MINI: &str = include_str!("../../../ui/widgets/mini-screen.slint");
    const ONBOARD: &str = include_str!("../../../ui/globals/onboard.slint");
    const PAGE: &str = include_str!("../../../ui/pages/onboarding.slint");
    const WELCOME: &str = include_str!("../../../ui/pages/onboarding/welcome.slint");
    const PLAYING: &str = include_str!("../../../ui/stage/playing.slint");
    const VOICE: &str = include_str!("../../../ui/overlays/voice.slint");

    fn at(source: &str, needle: &str) -> usize {
        source.find(needle).unwrap_or_else(|| panic!("{needle:?} is not in the source"))
    }

    // The window gives every key to the tour before it does anything with one, so Power and Voice cannot act for real
    // while it is up, nor a volume key reach the receiver.
    #[test]
    fn the_tour_takes_every_key_before_the_app_does() {
        let taken = at(APP, "if (Onboard.active)");
        for acted_on in ["hold.press-power()", "hold.press-home()", "hold.press-menu()", "Voice.press()", "hold.press-action(", "root.normal-key("] {
            assert!(taken < at(APP, acted_on), "the tour must come before {acted_on}");
        }
        let released = &APP[at(APP, "key-released(event) => {")..];
        assert!(at(released, "Onboard.active") < at(released, "hold.release-power()"), "a release is the tour's too");
    }

    // The tour's holds run on the hold overlay's own tokens, and neither spells a duration.
    #[test]
    fn the_holds_have_one_set_of_timings() {
        for token in ["hold-key:", "hold-key-lag:", "hold-power:", "hold-latch:"] {
            assert!(THEME.contains(&format!("out property <duration> {token}")), "{token} is a Motion token");
        }
        for (name, source) in [("hold.slint", HOLD), ("hold-ring.slint", HOLD_RING), ("mini-screen.slint", MINI), ("onboard.slint", ONBOARD), ("onboarding.slint", PAGE)] {
            for literal in ["650ms", "1200ms", "160ms", "900ms"] {
                assert!(!source.contains(literal), "{name} spells {literal}: use the Motion token");
            }
        }
        assert!(HOLD.contains("Motion.hold-key") && HOLD.contains("Motion.hold-power"));
        assert!(PAGE.contains("Motion.hold-key") && PAGE.contains("Motion.hold-power"));
        assert!(MINI.contains("Motion.hold-key") && MINI.contains("Motion.hold-power"));
    }

    // The small screen is the app's own pieces on the app's own data, never a copy of them.
    #[test]
    fn the_small_screen_is_built_from_the_real_primitives() {
        // The inputs are the remote's own; only a remote with none yet is lent the tour's.
        for needle in ["ChoiceList", "HoldRing", "rows: Menu.rows", "rows: root.sampled ? Sample.inputs : Control.input-choices", "VolumeReadout"] {
            assert!(MINI.contains(needle), "the small screen uses {needle}");
        }
        assert!(HOLD.contains("HoldRing"), "the hold overlay draws the same ring");
        for copy in ["Wi-Fi", "Feedback lab"] {
            assert!(!MINI.contains(copy) && !ONBOARD.contains(copy), "{copy} is a menu row: it is read from Menu.rows");
        }
    }

    // The screens on the first page are the stage's and the overlay's own components, bound to a sample; the app binds
    // the very same ones to its globals.
    #[test]
    fn the_welcome_screens_are_the_real_components() {
        for needle in ["PlayingScreen", "Library", "VoiceScreen"] {
            assert!(WELCOME.contains(needle), "the welcome page draws {needle}");
        }
        assert!(PLAYING.contains("inherits PlayingScreen") && VOICE.contains("VoiceScreen"));
        assert!(MINI.contains("VoiceScreen") && !MINI.contains("linear-gradient"), "the voice scene draws the real aurora");
    }
}
