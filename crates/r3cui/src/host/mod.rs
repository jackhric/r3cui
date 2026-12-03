//! r3cui's side of its drivers: `modules.json` (which drivers are set up, what global control points at, the input
//! list), the host that runs them, and the targets they last offered. The drivers themselves are integrations, each
//! its own crate on `r3cui-sdk`, listed by the app; nothing here names one. See `docs/drivers.md`.

pub mod config;
#[allow(clippy::module_inception)]
pub mod host;
pub mod inputs;
pub mod known;
pub mod registry;
#[cfg(test)]
pub mod testing;

pub use config::{Binding, Modules, Role, Slot, Store};
#[allow(unused_imports)] // the demo makes holds today; the Key actions page comes next
pub use config::HoldAction;
pub use host::{Host, KeyHold};
pub use inputs::Input;
pub use known::KnownTargets;
pub use registry::Registry;
