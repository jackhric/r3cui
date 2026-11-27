//! r3cui's own web configurator (`docs/configurator.md`): a page served from the remote, on the local network, to set
//! up integrations, global control and inputs from a computer. It is one half of the configurator
//! (`crate::configurator`), which switches it on and off and holds the key a browser signs in with.

pub(crate) mod server;

pub(crate) const PORT: u16 = 10781;
