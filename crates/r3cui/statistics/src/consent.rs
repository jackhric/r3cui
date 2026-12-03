//! The choice to send statistics, kept as `statistics.json` in r3cui's data folder. The file is the yes: no file, no
//! statistics, which is how a new install and one from before statistics existed both start. It holds a random id
//! made for this install, never anything read from the remote, and the day `active` last went. Turning statistics
//! off deletes it, so turning them on again is a new install.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE: &str = "statistics.json";
pub const TEMP: &str = "statistics.json.tmp";
const ID_BYTES: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    pub id: String,
    #[serde(default)]
    pub active_day: Option<i64>,
}

impl Consent {
    /// A yes, with a new id.
    pub fn new() -> std::io::Result<Self> {
        let mut bytes = [0u8; ID_BYTES];
        getrandom::getrandom(&mut bytes).map_err(std::io::Error::other)?;
        Ok(Self { id: bytes.iter().map(|b| format!("{b:02x}")).collect(), active_day: None })
    }

    /// The yes kept in `dir`, if there is one. A file whose id is not one r3cui made counts as no.
    pub fn load(dir: &Path) -> Option<Self> {
        let consent: Self = serde_json::from_str(&std::fs::read_to_string(dir.join(FILE)).ok()?).ok()?;
        consent.id_is_ours().then_some(consent)
    }

    fn id_is_ours(&self) -> bool {
        self.id.len() == ID_BYTES * 2 && self.id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }

    /// Written beside and renamed over, so a power loss leaves the old file or the new one.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(TEMP), serde_json::to_vec(self)?)?;
        std::fs::rename(dir.join(TEMP), dir.join(FILE))
    }

    /// No statistics: the id is gone with the file.
    pub fn forget(dir: &Path) -> std::io::Result<()> {
        remove(&dir.join(TEMP))?;
        remove(&dir.join(FILE))
    }
}

/// Gone already is gone.
fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_file_is_no_and_turning_off_forgets_the_id() {
        let dir = std::env::temp_dir().join(format!("r3cui-consent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(Consent::load(&dir), None, "a new install, or one from before statistics, sends nothing");
        let first = Consent::new().unwrap();
        first.save(&dir).unwrap();
        assert_eq!(Consent::load(&dir), Some(first.clone()));
        Consent::forget(&dir).unwrap();
        assert_eq!(Consent::load(&dir), None);
        let again = Consent::new().unwrap();
        assert_ne!(again.id, first.id, "turned on again, it is a new install");
        std::fs::write(dir.join(FILE), r#"{"id": "192.168.1.20"}"#).unwrap();
        assert_eq!(Consent::load(&dir), None, "an id r3cui did not make is not used");
        std::fs::write(dir.join(FILE), "not json").unwrap();
        assert_eq!(Consent::load(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
