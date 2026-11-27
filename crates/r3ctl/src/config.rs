//! Where the remote is and its key: the environment, else what `r3ctl connect` saved.

use anyhow::{anyhow, Context};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const HOST_ENV: &str = "R3CTL_HOST";
const KEY_ENV: &str = "R3CTL_KEY";
const DESKTOP_DEMO: &str = "127.0.0.1";
const DIR: &str = "r3ctl";

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// `ip:port`.
    pub host: String,
    pub key: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    host: Option<String>,
    key: Option<String>,
}

fn under(var: &str, fallback: &[&str]) -> Option<PathBuf> {
    let base = std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        Some(fallback.iter().fold(home, |p, part| p.join(part)))
    })?;
    Some(base.join(DIR))
}

fn config_path() -> Option<PathBuf> {
    Some(under("XDG_CONFIG_HOME", &[".config"])?.join("config.toml"))
}

pub fn history_path() -> Option<PathBuf> {
    Some(under("XDG_STATE_HOME", &[".local", "state"])?.join("history"))
}

fn saved() -> Saved {
    config_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

pub fn with_port(host: &str) -> String {
    if host.contains(':') { host.to_owned() } else { format!("{host}:{}", r3ctl::PORT) }
}

pub fn resolve() -> anyhow::Result<Target> {
    let saved = saved();
    let env = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
    let host = env(HOST_ENV).or(saved.host).unwrap_or_else(|| DESKTOP_DEMO.into());
    let key = env(KEY_ENV).or(saved.key).ok_or_else(|| anyhow!("no key: run `r3ctl connect <host> <key>` with the key shown on the remote, or set {KEY_ENV}"))?;
    Ok(Target { host: with_port(&host), key })
}

/// Remembers the remote; a key left out keeps the one saved. The file holds the key, so only its owner reads it.
pub fn save(host: &str, key: Option<&str>) -> anyhow::Result<PathBuf> {
    let path = config_path().ok_or_else(|| anyhow!("no home folder to keep the connection in"))?;
    let key = key.map(str::to_owned).or(saved().key);
    let text = toml::to_string(&Saved { host: Some(host.to_owned()), key })?;
    std::fs::create_dir_all(path.parent().expect("a file in a folder"))?;
    std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(path)
}
