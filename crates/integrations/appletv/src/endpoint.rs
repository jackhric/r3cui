use crate::discovery;
use crate::error::Result;

/// Where an Apple TV is: an IP address or a name. The Companion port is not fixed, so unless one is given it is
/// asked of the TV itself each time (`discovery`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: Option<u16>,
    /// The port that worked before, tried when the TV does not answer the question (as when it sleeps).
    pub last_port: Option<u16>,
}

impl Endpoint {
    pub fn new(host: impl Into<String>) -> Self {
        Self { host: host.into(), port: None, last_port: None }
    }

    pub fn with_port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }

    pub fn with_last_port(mut self, port: Option<u16>) -> Self {
        self.last_port = port;
        self
    }

    pub(crate) async fn resolve_port(&self) -> Result<u16> {
        if let Some(port) = self.port {
            return Ok(port);
        }
        match discovery::companion_port(&self.host).await {
            Ok(port) => Ok(port),
            Err(e) => self.last_port.ok_or(e),
        }
    }
}

/// `host` or `host:port`; an IPv6 address with a port goes in brackets.
impl From<&str> for Endpoint {
    fn from(text: &str) -> Self {
        let text = text.trim();
        let bracketed = text.strip_prefix('[').and_then(|rest| rest.split_once("]:"));
        let plain = text.split_once(':').filter(|(host, _)| !host.contains('[') && text.matches(':').count() == 1);
        match bracketed.or(plain).and_then(|(host, port)| Some((host, port.parse().ok()?))) {
            Some((host, port)) => Self::new(host).with_port(port),
            None => Self::new(text.trim_start_matches('[').trim_end_matches(']')),
        }
    }
}

impl From<String> for Endpoint {
    fn from(text: String) -> Self {
        Self::from(text.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_may_carry_its_port() {
        assert_eq!(Endpoint::from("192.168.1.20"), Endpoint::new("192.168.1.20"));
        assert_eq!(Endpoint::from(" tv.local:49153 "), Endpoint::new("tv.local").with_port(49153));
        assert_eq!(Endpoint::from("fe80::1"), Endpoint::new("fe80::1"));
        assert_eq!(Endpoint::from("[fe80::1]"), Endpoint::new("fe80::1"));
        assert_eq!(Endpoint::from("[fe80::1]:7000"), Endpoint::new("fe80::1").with_port(7000));
        assert_eq!(Endpoint::from("tv:notaport"), Endpoint::new("tv:notaport"));
    }
}
