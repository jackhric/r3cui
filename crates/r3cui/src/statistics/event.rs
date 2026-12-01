//! What r3cui may tell a statistics server, and nothing more. Every event is built here from typed values, each checked
//! against a closed list or a strict pattern, so an address, a PIN, a name or an error's message has no way into one.
//! Knows no backend: `umami.rs` turns an `Event` into its request.

use semver::{BuildMetadata, Prerelease, Version};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Name {
    /// This remote is in use today.
    Active,
    Error,
}

/// What went wrong, from a closed list. There is no free text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Problem {
    /// The remote's own core did not answer for a while.
    CoreUnreachable,
    /// r3cui's own update did not install.
    UpdateFailed,
    /// An integration in use could not reach its device for a while.
    DriverDown,
}

impl Problem {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::CoreUnreachable => "core-unreachable",
            Self::UpdateFailed => "update-failed",
            Self::DriverDown => "driver-down",
        }
    }
}

/// The property names an event can carry, for every backend.
pub(crate) mod key {
    pub(crate) const VERSION: &str = "version";
    pub(crate) const PROBLEM: &str = "problem";
    pub(crate) const INTEGRATION: &str = "integration";
}

/// A version that is not a plain release, such as one with an unusual pre-release.
pub(crate) const CUSTOM: &str = "custom";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) name: Name,
    pub(crate) version: String,
    pub(crate) problem: Option<Problem>,
    /// An integration's type id, always one of the build's own (`kodi`), never an instance or a device.
    pub(crate) integration: Option<&'static str>,
}

impl Event {
    pub(crate) fn active(version: &str) -> Self {
        Self { name: Name::Active, version: release(version), problem: None, integration: None }
    }

    /// `integration` is kept only for `DriverDown`, and only when it is one of `known`.
    pub(crate) fn error(version: &str, problem: Problem, integration: Option<&str>, known: &[&'static str]) -> Self {
        let integration = integration.filter(|_| problem == Problem::DriverDown).and_then(|k| known.iter().find(|&&id| id == k).copied());
        Self { name: Name::Error, version: release(version), problem: Some(problem), integration }
    }

    /// The properties as name and value, in a fixed order.
    pub(crate) fn properties(&self) -> Vec<(&'static str, &str)> {
        let mut out = vec![(key::VERSION, self.version.as_str())];
        if let Some(p) = self.problem {
            out.push((key::PROBLEM, p.id()));
        }
        if let Some(i) = self.integration {
            out.push((key::INTEGRATION, i));
        }
        out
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

    const KNOWN: &[&str] = &["homeassistant", "kodi", "androidtv", "appletv"];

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
    fn an_integration_is_named_only_by_a_known_type_and_only_when_it_failed() {
        let down = Event::error("0.4.0", Problem::DriverDown, Some("kodi"), KNOWN);
        assert_eq!(down.properties(), [("version", "0.4.0"), ("problem", "driver-down"), ("integration", "kodi")]);
        assert_eq!(Event::error("0.4.0", Problem::DriverDown, Some("192.168.1.20"), KNOWN).integration, None);
        assert_eq!(Event::error("0.4.0", Problem::UpdateFailed, Some("kodi"), KNOWN).integration, None);
        assert_eq!(Event::active("0.4.0").properties(), [("version", "0.4.0")]);
    }
}
