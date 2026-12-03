//! Reset: what r3cui keeps in its data folder, gone, so the next start is a first run. The list is by name: on the
//! desktop the folder is `./config`, which also holds `settings.json` and the fakes' files, none of them r3cui's to
//! delete.

use crate::app::{boot, onboarding, prefs};
use crate::clock;
use crate::configurator;
use crate::host::config::{KNOWN_FILE, MODULES_FILE};
use crate::remote::software::UPDATE_FOLDER;
use crate::statistics;
use std::path::Path;

/// Everything r3cui writes into the data folder, each next to the temp file it is written through. Not the marker
/// that tells the next start to switch the core's web configurator off again (`remote::software`): that is a debt to
/// the core, not r3cui's own data, and erasing it would leave the web configurator on.
const FILES: [&str; 10] = [MODULES_FILE, KNOWN_FILE, prefs::FILE, clock::FILE, configurator::FILE, configurator::LEGACY_FILE, onboarding::SEEN, boot::LAST_BOOT, UPDATE_FOLDER, statistics::FILE];

const WRITTEN_THROUGH_TEMP: [&str; 5] = [MODULES_FILE, KNOWN_FILE, prefs::FILE, clock::FILE, statistics::FILE];

/// Removes what r3cui keeps in `dir`, leaving the folder and anything else in it. What could not be removed comes back
/// as one message.
pub(crate) fn wipe(dir: &Path) -> Result<(), String> {
    let temps = WRITTEN_THROUGH_TEMP.map(|name| format!("{name}.tmp"));
    let failed: Vec<String> = FILES
        .iter()
        .copied()
        .chain(temps.iter().map(String::as_str))
        .filter_map(|name| {
            let path = dir.join(name);
            let gone = if path.is_dir() { std::fs::remove_dir_all(&path) } else { crate::app::session::forget(&path) };
            gone.err().map(|e| format!("{}: {e}", path.display()))
        })
        .collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::settings::Settings;
    use crate::host::{KnownTargets, Modules, Store};

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("r3cui-reset-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn everything_r3cui_writes_is_removed_and_nothing_else() {
        let dir = temp("all");
        Store::new(&dir, None).save(&Modules::default()).unwrap();
        KnownTargets::default().save(&Store::new(&dir, None).known_path()).unwrap();
        prefs::Prefs::first(&Settings::default()).save(&dir).unwrap();
        onboarding::mark_seen(&dir).unwrap();
        boot::set_shown(&dir, true).unwrap();
        for name in [clock::FILE, configurator::FILE, configurator::LEGACY_FILE, statistics::FILE] {
            std::fs::write(dir.join(name), "{}").unwrap();
        }
        for name in WRITTEN_THROUGH_TEMP {
            std::fs::write(dir.join(format!("{name}.tmp")), "half").unwrap();
        }
        std::fs::create_dir_all(dir.join(UPDATE_FOLDER)).unwrap();
        std::fs::write(dir.join(UPDATE_FOLDER).join("r3cui-0.3.0.tar.gz"), "x").unwrap();
        for name in FILES {
            assert!(dir.join(name).exists(), "the test wrote no {name}");
        }
        let (settings, marker) = (dir.join("settings.json"), dir.join("web-configurator-was-off"));
        std::fs::write(&settings, "{}").unwrap();
        std::fs::write(&marker, "").unwrap();

        wipe(&dir).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["settings.json", "web-configurator-was-off"]);
        assert!(onboarding::needed(&dir), "the tour is due again");
        assert!(!boot::shown(&dir));
        wipe(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_that_is_not_there_is_already_reset() {
        assert_eq!(wipe(&std::env::temp_dir().join("r3cui-reset-missing")), Ok(()));
    }
}
