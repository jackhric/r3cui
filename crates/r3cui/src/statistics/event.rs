//! What r3cui may tell a statistics server, and nothing more: that this remote is in use, with r3cui's version. The
//! version is checked against a strict pattern, so nothing else has a way into an event.
//! Knows no backend: `umami.rs` turns an `Event` into its request.

use semver::{BuildMetadata, Prerelease, Version};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Name {
    /// This remote is in use today.
    Active,
}

/// The property names an event can carry, for every backend.
pub(crate) mod key {
    pub(crate) const VERSION: &str = "version";
}

/// A version that is not a plain release, such as one with an unusual pre-release.
pub(crate) const CUSTOM: &str = "custom";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) name: Name,
    pub(crate) version: String,
}

impl Event {
    pub(crate) fn active(version: &str) -> Self {
        Self { name: Name::Active, version: release(version) }
    }

    /// The properties as name and value, in a fixed order.
    pub(crate) fn properties(&self) -> Vec<(&'static str, &str)> {
        vec![(key::VERSION, self.version.as_str())]
    }
}

/// `0.4.0` or `0.5.0-rc.1`: the build's commit and features are dropped, and anything stranger is `custom`.
fn release(version: &str) -> String {
    let Ok(mut v) = Version::parse(version) else { return CUSTOM.into() };
    v.build = BuildMetadata::EMPTY;
    if !v.pre.is_empty() && !plain_pre(&v.pre) {
        return CUSTOM.into();
    }
    v.to_string()
}

/// `alpha`, `beta.2`, `rc.1`: a word, then at most one number.
fn plain_pre(pre: &Prerelease) -> bool {
    let mut parts = pre.as_str().split('.');
    let word = parts.next().unwrap_or_default();
    let number = parts.next();
    (1..=8).contains(&word.len())
        && word.bytes().all(|b| b.is_ascii_lowercase())
        && number.is_none_or(|n| (1..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
        && parts.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_the_release_alone() {
        assert_eq!(Event::active("0.4.0").version, "0.4.0");
        assert_eq!(Event::active("0.4.0+g1eb1474.demo").version, "0.4.0");
        assert_eq!(Event::active("0.5.0-rc.1").version, "0.5.0-rc.1");
        for odd in ["0.4.0-192.168.1.20", "0.4.0-pin.1234.5678", "", "10.0.0.5", "0.4.0 1234", "0.4.0-x.1.2"] {
            assert_eq!(Event::active(odd).version, CUSTOM, "{odd}");
        }
    }

    #[test]
    fn active_carries_the_version_alone() {
        assert_eq!(Event::active("0.4.0").properties(), [("version", "0.4.0")]);
    }
}
