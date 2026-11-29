//! What r3cui remembers between launches, by name, for the `flag` command. Each is on once the thing has happened;
//! switching one off makes the next launch behave as if it had not.

use crate::app::{boot, onboarding};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flag {
    /// The first-run tour has been left: off, and it opens at the next launch.
    OnboardingSeen,
    /// The boot logo has played since the remote turned on: off, and it plays at the next launch.
    BootShown,
}

impl Flag {
    pub(crate) const ALL: [Self; 2] = [Self::OnboardingSeen, Self::BootShown];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::OnboardingSeen => "onboarding-seen",
            Self::BootShown => "boot-shown",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }

    pub(crate) fn get(self, dir: &Path) -> bool {
        match self {
            Self::OnboardingSeen => !onboarding::needed(dir),
            Self::BootShown => boot::shown(dir),
        }
    }

    pub(crate) fn set(self, dir: &Path, on: bool) -> std::io::Result<()> {
        match (self, on) {
            (Self::OnboardingSeen, true) => onboarding::mark_seen(dir),
            (Self::OnboardingSeen, false) => onboarding::forget(dir),
            (Self::BootShown, on) => boot::set_shown(dir, on),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_flag_goes_by_its_name_and_keeps_what_it_is_set_to() {
        let dir = std::env::temp_dir().join(format!("r3cui-flags-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for flag in Flag::ALL {
            assert_eq!(Flag::from_name(flag.name()), Some(flag));
            assert!(!flag.get(&dir), "{flag:?} starts off");
            flag.set(&dir, true).unwrap();
            assert!(flag.get(&dir), "{flag:?} on");
            flag.set(&dir, false).unwrap();
            flag.set(&dir, false).unwrap();
            assert!(!flag.get(&dir), "{flag:?} off");
        }
        assert_eq!(Flag::from_name("nope"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
