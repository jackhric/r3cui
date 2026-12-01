//! The colours an input can be given: the interface takes the colour of the input that is on.

use crate::i18n;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Swatch {
    /// What `modules.json` keeps.
    pub id: &'static str,
    pub rgb: (u8, u8, u8),
}

const fn swatch(id: &'static str, rgb: u32) -> Swatch {
    Swatch { id, rgb: ((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8) }
}

impl Swatch {
    pub(crate) fn name(&self) -> &'static str {
        match self.id {
            "red" => i18n::tr("Red"),
            "orange" => i18n::tr("Orange"),
            "amber" => i18n::tr("Amber"),
            "green" => i18n::tr("Green"),
            "teal" => i18n::tr("Teal"),
            "blue" => i18n::tr("Blue"),
            "indigo" => i18n::tr("Indigo"),
            "violet" => i18n::tr("Violet"),
            "pink" => i18n::tr("Pink"),
            _ => i18n::tr("White"),
        }
    }
}

pub(crate) const SWATCHES: [Swatch; 10] = [
    swatch("red", 0xE8343A),
    swatch("orange", 0xF2762E),
    swatch("amber", 0xF2B84B),
    swatch("green", 0x3DDC84),
    swatch("teal", 0x2EC4B6),
    swatch("blue", 0x3B82F6),
    swatch("indigo", 0x6366F1),
    swatch("violet", 0xA855F7),
    swatch("pink", 0xEC4899),
    swatch("white", 0xF1F3F3),
];

pub(crate) fn by_id(id: &str) -> Option<&'static Swatch> {
    SWATCHES.iter().find(|s| s.id == id)
}
