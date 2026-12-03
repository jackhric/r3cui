//! The marks an input can wear: one file per section of the picker, each mark named once. All are 24x24 filled SVG
//! path data, drawn by `Logo`. Most are from the simple-icons set (CC0); Bazzite's is its own (Apache-2.0); the
//! Nintendo 64 and Dreamcast marks are traced from their logos; the Plex, HDMI, TV and controller marks are r3cui's
//! drawings. Trademarks belong to their owners.
//!
//! A new mark is a `const` in its section's file, added to that file's `SECTION`. A new section is a file and a line
//! in `SECTIONS`. Ids are kept in `modules.json`, so one in use is never renamed.

mod consoles;
mod general;
mod linux;
mod media;
mod pc;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    /// What `modules.json` keeps.
    pub id: &'static str,
    pub name: &'static str,
    pub path: &'static str,
}

pub(crate) struct Section {
    pub name: &'static str,
    pub marks: &'static [Mark],
}

/// The picker's sections, in its order.
pub(crate) const SECTIONS: [Section; 5] = [general::SECTION, consoles::SECTION, pc::SECTION, linux::SECTION, media::SECTION];

impl Mark {
    /// The name in the current language: brands keep theirs.
    pub(crate) fn label(&self) -> &'static str {
        match self.name {
            "Generic" => crate::i18n::tr("Generic"),
            "Controller" => crate::i18n::tr("Controller"),
            "Music" => crate::i18n::tr("Music"),
            name => name,
        }
    }
}

impl Section {
    pub(crate) fn label(&self) -> &'static str {
        match self.name {
            "General" => crate::i18n::tr("General"),
            "Consoles" => crate::i18n::tr("Consoles"),
            "PC and emulation" => crate::i18n::tr("PC and emulation"),
            "Media" => crate::i18n::tr("Media"),
            name => name,
        }
    }
}

pub(crate) use consoles::{PLAYSTATION, XBOX};
pub(crate) use general::{CONTROLLER, TV};
pub(crate) use media::KODI;

/// The mark for an input nothing else is known about.
pub(crate) const GENERIC: &Mark = &general::GENERIC;

pub(crate) fn all() -> impl Iterator<Item = &'static Mark> {
    SECTIONS.iter().flat_map(|s| s.marks)
}

pub(crate) fn by_id(id: &str) -> Option<&'static Mark> {
    all().find(|m| m.id == id)
}

/// A mark found from an input's name, for an input given none and with no driver to give one.
pub(crate) fn guess(name: &str) -> &'static Mark {
    const WORDS: [(&[&str], &Mark); 6] = [
        (&["playstation", "ps4", "ps5"], &consoles::PLAYSTATION),
        (&["xbox"], &consoles::XBOX),
        (&["android", "shield", "google"], &media::ANDROID),
        (&["apple"], &media::APPLE),
        (&["bluetooth"], &general::BLUETOOTH),
        (&["heos", "music", "tuner", "phono", "cd"], &general::MUSIC),
    ];
    let name = name.to_lowercase();
    WORDS.iter().find(|(words, _)| words.iter().any(|w| name.contains(w))).map_or(GENERIC, |(_, mark)| mark)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mark_has_its_own_id_a_name_and_a_path() {
        let ids: std::collections::BTreeSet<_> = all().map(|m| m.id).collect();
        assert_eq!(ids.len(), all().count(), "an id is used twice");
        assert!(all().all(|m| !m.name.is_empty() && m.path.starts_with(['M', 'm'])));
        assert!(all().all(|m| by_id(m.id) == Some(m)));
    }

    #[test]
    fn a_name_finds_its_brand_or_else_the_generic_mark() {
        assert_eq!(guess("PLAYSTATION 5").id, "playstation");
        assert_eq!(guess("Nvidia Shield").id, "android");
        assert_eq!(guess("Apple TV").id, "apple");
        assert_eq!(guess("CBL/SAT"), GENERIC);
    }
}
