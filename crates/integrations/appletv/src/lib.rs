//! r3cui's own client for the Apple TV's Companion Link protocol, the one Apple's own Remote app speaks. Apple
//! publishes no API for it; this follows pyatv (github.com/postlund/pyatv, MIT), the reference every open
//! implementation is checked against, and through it Unfolded Circle's and Home Assistant's integrations. The
//! design is in docs/appletv-client.md.
//!
//! `pair` and `Pairing::finish` introduce this remote to the TV with the code it shows, giving `Credentials`;
//! `connect` follows the TV with them and returns an `AppleTvHandle`.
//!
//! With the default `driver` feature it is also the r3cui integration: `driver` holds its spec and its driver, on
//! `r3cui-sdk`, and `driver::INTEGRATION` is what the app lists. See docs/drivers.md.

#[cfg(feature = "driver")]
pub mod driver;
mod channel;
mod credentials;
mod crypto;
mod discovery;
mod endpoint;
mod error;
mod hap;
pub mod opack;
mod pairing;
mod playing;
mod plist;
pub mod protocol;
mod session;
mod srp;
mod state;
#[cfg(feature = "testing")]
pub mod testing;
mod tlv8;
mod verify;

pub use credentials::Credentials;
pub use endpoint::Endpoint;
pub use error::{Error, Result};
pub use pairing::{pair, Pairing, CODE_LEN};
pub use playing::Playing;
pub use protocol::{Attention, HidCommand, MediaCommand};
pub use session::{connect, AppleTvHandle};
pub use state::{Link, TvState};
