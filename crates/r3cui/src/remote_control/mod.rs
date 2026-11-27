//! Remote control: a server for r3ctl, so the remote can be watched and driven from the local network
//! (`crates/r3ctl` is the protocol). It is one half of the configurator (`crate::configurator`), which switches it
//! on and off and holds the key a client proves it has without sending it. While on it waits on its socket and works
//! only when asked, so a remote on battery pays only for use.

mod act;
pub(crate) mod server;
