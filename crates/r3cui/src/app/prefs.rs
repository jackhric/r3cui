//! What the user switches on the remote itself and r3cui keeps: `prefs.json` beside `modules.json`, in the one
//! place the remote lets r3cui write. `settings.json` comes with the archive and is never written; it only says
//! what a switch is before the user has touched it.

use crate::app::settings::Settings;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const FILE: &str = "prefs.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Prefs {
    /// Cue sounds.
    pub sound: bool,
    pub haptics: bool,
}

impl Prefs {
    /// As r3cui comes: silent, with haptics, unless `settings.json` says otherwise.
    pub(crate) fn first(settings: &Settings) -> Self {
        Self { sound: settings.sound_enabled.unwrap_or(false), haptics: settings.haptics_enabled.unwrap_or(true) }
    }

    /// What was saved in `dir`, or else `first`. A file that does not parse is said so and passed over.
    pub(crate) fn load(dir: &Path, first: Self) -> Self {
        let path = dir.join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!("{}: {e}", path.display());
                first
            }),
            Err(_) => first,
        }
    }

    /// Written beside and renamed over, so a power loss leaves the old file or the new one.
    pub(crate) fn save(self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{FILE}.tmp"));
        std::fs::write(&tmp, serde_json::to_vec(&self)?)?;
        std::fs::rename(tmp, dir.join(FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_come_silent_with_haptics_and_stay_as_they_were_left() {
        let dir = std::env::temp_dir().join(format!("r3cui-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = Prefs::first(&Settings::default());
        assert_eq!(first, Prefs { sound: false, haptics: true });
        assert_eq!(Prefs::load(&dir, first), first, "nothing saved yet");
        Prefs { sound: true, haptics: false }.save(&dir).unwrap();
        assert_eq!(Prefs::load(&dir, first), Prefs { sound: true, haptics: false });
        std::fs::write(dir.join(FILE), "not json").unwrap();
        assert_eq!(Prefs::load(&dir, first), first, "a broken file is passed over");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
