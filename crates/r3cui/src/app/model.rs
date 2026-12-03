//! Everything the screen shows, independent of where it came from.

use crate::app::swatch::Swatch;
use r3cui_sdk::api::{KeyLight, Status};
use crate::host::KeyHold;
use crate::remote::wifi;

/// Everything the screen shows, independent of where it came from.
#[derive(Clone, Debug, Default)]
pub(crate) struct Model {
    pub volume: i32,
    /// Something is set up as global volume.
    pub has_volume: bool,
    /// Whether global control's volume, power and voice can be used, or why not.
    pub volume_reach: Reach,
    pub power_reach: Reach,
    pub voice_reach: Reach,
    pub muted: bool,
    /// The input on now, by id.
    pub input: String,
    /// The inputs to choose from, in order, hidden ones left out.
    pub inputs: Vec<InputEntry>,
    /// Why `inputs` is empty.
    pub no_inputs: NoInputs,
    /// Something takes voice: the voice key talks instead of opening the inputs.
    pub has_voice: bool,
    /// The keys that run something when held.
    pub holds: Vec<KeyHold>,
    /// The voice session on screen.
    pub voice: Option<r3cui_sdk::api::Voice>,
    /// The input on now has something in its UI slot: the home page is its stage.
    pub staged: bool,
    /// The input was just picked here and the source has not confirmed it yet.
    pub switching: bool,
    pub title: String,
    pub paused: bool,
    pub duration: f64,
    pub position: f64,
    pub media_format: String,
    pub media_sub: String,
    /// The app in front on the input's screen slot, when it has one.
    pub app: String,
    pub battery: i32,
    /// On the dock or a cable.
    pub charging: bool,
    /// The highest volume allowed (the device's own volume limit), on the same scale as `volume`.
    pub volume_max: i32,
    pub awake: bool,
    pub power_on: bool,
    pub wifi_ssid: String,
    pub wifi: Vec<wifi::Network>,
    /// The saved networks, in range or not.
    pub wifi_saved: Vec<wifi::Network>,
    /// The link to the connected network.
    pub wifi_link: Option<wifi::LinkInfo>,
    /// The preferred Wi-Fi band as the core names it: "a" 5 GHz, "b" 2.4 GHz; empty when unknown.
    pub wifi_band: String,
    pub scanning: bool,
    pub warning: String,
    pub key_light: KeyLight,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct InputEntry {
    pub id: String,
    pub name: String,
    /// Its mark, as SVG path data: the one the user gave it, or the mark of the driver in its slots, or one found
    /// from its name.
    pub icon: &'static str,
    /// The colour the user gave it.
    pub colour: Option<&'static Swatch>,
}

/// Why there are no inputs to choose from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum NoInputs {
    /// There are some.
    #[default]
    No,
    /// No Inputs device and nothing made by hand.
    Nothing,
    /// There are inputs, and every one is hidden.
    Hidden,
    /// The integration the inputs come from has not listed them: it is down, connecting or not set up.
    Source(Source),
}

/// Whether a global control role (volume, power, voice) can be used, and if not, why.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Reach {
    #[default]
    Ready,
    /// Nothing is bound to it in Global control.
    NotSetUp,
    /// Bound, but its integration is unreachable, or not set up or paired yet.
    Source(Source),
}

/// The integration something relies on, as a notice names it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Source {
    pub name: String,
    pub icon: &'static str,
    pub address: Option<String>,
    pub status: Status,
}
