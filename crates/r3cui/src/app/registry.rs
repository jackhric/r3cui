//! The integrations this build of r3cui carries: the one list of them. An integration is its own crate on
//! `r3cui-sdk`; carrying another is a dependency in Cargo.toml and a line here.

use crate::host::Registry;
use r3cui_sdk::Integration;

const CARRIED: &[Integration] = &[
    homeassistant::driver::INTEGRATION,
    kodi::driver::INTEGRATION,
    androidtv::driver::INTEGRATION,
    appletv::driver::INTEGRATION,
    #[cfg(feature = "demo")]
    crate::app::demo::integration::INTEGRATION,
];

pub(crate) fn registry() -> Registry {
    Registry::of(CARRIED)
}

/// The type ids of the integrations this build carries for real, not the demo's.
pub(crate) fn kinds() -> Vec<&'static str> {
    let ids = CARRIED.iter().map(|i| i.spec.id);
    #[cfg(feature = "demo")]
    let ids = ids.filter(|&id| id != crate::app::demo::integration::INTEGRATION.spec.id);
    ids.collect()
}
