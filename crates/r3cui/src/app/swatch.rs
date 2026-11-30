//! The colours an input can be given: the interface takes the colour of the input that is on.

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Swatch {
    /// What `modules.json` keeps.
    pub id: &'static str,
    pub name: &'static str,
    pub rgb: (u8, u8, u8),
}

const fn swatch(id: &'static str, name: &'static str, rgb: u32) -> Swatch {
    Swatch { id, name, rgb: ((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8) }
}

pub(crate) const SWATCHES: [Swatch; 10] = [
    swatch("red", "Red", 0xE8343A),
    swatch("orange", "Orange", 0xF2762E),
    swatch("amber", "Amber", 0xF2B84B),
    swatch("green", "Green", 0x3DDC84),
    swatch("teal", "Teal", 0x2EC4B6),
    swatch("blue", "Blue", 0x3B82F6),
    swatch("indigo", "Indigo", 0x6366F1),
    swatch("violet", "Violet", 0xA855F7),
    swatch("pink", "Pink", 0xEC4899),
    swatch("white", "White", 0xF1F3F3),
];

pub(crate) fn by_id(id: &str) -> Option<&'static Swatch> {
    SWATCHES.iter().find(|s| s.id == id)
}
