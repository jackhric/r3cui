//! The boot logo is for the remote turning on, not for the UI restarting (an update, a crash) while it stays on.

use crate::view::idle::poke;
use crate::{AppWindow, Sys};
use slint::ComponentHandle;
use std::path::Path;

/// The kernel's id for this boot: a new one every time the remote turns on.
const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";
/// The boot r3cui last started in, kept in its data folder.
const LAST_BOOT: &str = "last-boot";

/// Whether to show the logo at launch: always when asked for (`--boot`), and on the remote at the first launch since
/// it turned on.
pub(crate) fn splashes(asked: bool, dir: &Path) -> bool {
    asked || (cfg!(feature = "device") && first_since_boot(dir, Path::new(BOOT_ID)))
}

/// Puts the logo up on a lit screen; it takes itself down. UI thread only.
pub(crate) fn play(app: &AppWindow) {
    // So that on the charger the remote does not go dark under the logo.
    poke();
    app.global::<Sys>().set_charge_card(false);
    app.global::<Sys>().set_resting(false);
    app.set_booting(true);
    #[cfg(feature = "device")]
    crate::hardware::frames::kick();
}

/// Whether the logo has had its launch since the remote turned on.
pub(crate) fn shown(dir: &Path) -> bool {
    shown_in(dir, Path::new(BOOT_ID)).unwrap_or(false)
}

/// Off makes the next launch the first since the remote turned on, so the logo shows again.
pub(crate) fn set_shown(dir: &Path, on: bool) -> std::io::Result<()> {
    if on {
        return keep(dir, Path::new(BOOT_ID));
    }
    match std::fs::remove_file(dir.join(LAST_BOOT)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn shown_in(dir: &Path, boot_id: &Path) -> std::io::Result<bool> {
    let id = std::fs::read_to_string(boot_id)?;
    Ok(std::fs::read_to_string(dir.join(LAST_BOOT)).is_ok_and(|last| last == id))
}

fn keep(dir: &Path, boot_id: &Path) -> std::io::Result<()> {
    let id = std::fs::read_to_string(boot_id)?;
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(LAST_BOOT), id)
}

fn first_since_boot(dir: &Path, boot_id: &Path) -> bool {
    match shown_in(dir, boot_id) {
        Ok(true) => false,
        Ok(false) => {
            if let Err(e) = keep(dir, boot_id) {
                tracing::warn!("could not keep which boot this is: {e}");
            }
            true
        }
        Err(e) => {
            tracing::warn!("no boot logo: {} is not readable: {e}", boot_id.display());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_for_each_time_the_remote_turns_on() {
        let dir = std::env::temp_dir().join(format!("r3cui-boot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let id = dir.join("boot_id");
        let data = dir.join("data");
        assert!(!first_since_boot(&data, &id));
        std::fs::write(&id, "one").unwrap();
        assert!(first_since_boot(&data, &id));
        assert!(!first_since_boot(&data, &id));
        std::fs::write(&id, "two").unwrap();
        assert!(first_since_boot(&data, &id));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
