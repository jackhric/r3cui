//! The r3cui configurator (`docs/configurator.md`): one switch for the two servers that reach r3cui over the local
//! network, remote control (`remote_control`, for r3ctl and agents) and the web configurator (`webconfig`). Both listen
//! while it is on and are gated by the same key, shown in Settings → System → Configurator. While off nothing listens.

use crate::app::session::data_dir;
use crate::app::UiAction;
use crate::{AppWindow, Configurator};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

pub(crate) const FILE: &str = "configurator.json";
/// What the switch and key were kept in before the two servers shared one.
pub(crate) const LEGACY_FILE: &str = "remote-control.json";
/// Set to a key to switch the configurator on with it, for a test install that a tool must reach at once.
const KEY_ENV: &str = "R3CUI_CONFIGURATOR_KEY";
/// Easy to read off the screen and type: no 0/O, 1/I/L.
const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const KEY_LEN: usize = 10;
/// The QR code on the settings page, in pixels a side at most.
pub(crate) const QR_SIZE: u32 = 176;
/// After this many wrong keys, on either server, nobody gets in for a while.
const MISSES_ALLOWED: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Config {
    enabled: bool,
    key: String,
}

fn load(dir: &Path) -> Config {
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok().and_then(|t| serde_json::from_str::<Config>(&t).ok());
    if let Some(config) = read(FILE) {
        return config;
    }
    let Some(config) = read(LEGACY_FILE) else { return Config::default() };
    save(dir, &config);
    config
}

fn save(dir: &Path, config: &Config) {
    let path = dir.join(FILE);
    if let Err(e) = serde_json::to_string_pretty(config).map_err(std::io::Error::other).and_then(|t| std::fs::write(&path, t)) {
        tracing::warn!("configurator: saving {}: {e}", path.display());
    }
}

pub(crate) fn random_key() -> String {
    let mut bytes = [0u8; KEY_LEN];
    getrandom::getrandom(&mut bytes).expect("the system's random source");
    let chars: String = bytes.iter().map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char).collect();
    format!("{}-{}", &chars[..KEY_LEN / 2], &chars[KEY_LEN / 2..])
}

/// A key as typed by a person: the dash, spaces and the case do not matter.
pub(crate) fn same_key(typed: &str, key: &str) -> bool {
    r3ctl::same(&r3ctl::canonical_key(typed), &r3ctl::canonical_key(key))
}

/// The switch and the key, and what both servers listen by.
#[derive(Clone)]
struct Switch {
    config: Arc<Mutex<Config>>,
    /// The key while it is on, `None` while off.
    serving: watch::Sender<Option<String>>,
    dir: PathBuf,
    /// Kept off disk: a key from the environment is for one test run.
    from_env: bool,
}

impl Switch {
    fn new(dir: PathBuf, env_key: Option<String>) -> Self {
        let (config, from_env) = match env_key {
            Some(key) if !key.is_empty() => (Config { enabled: true, key }, true),
            _ => (load(&dir), false),
        };
        let (serving, _) = watch::channel(config.enabled.then(|| config.key.clone()));
        Self { config: Arc::new(Mutex::new(config)), serving, dir, from_env }
    }

    fn toggle(&self) -> Config {
        self.change(|c| {
            c.enabled = !c.enabled;
            if c.enabled && c.key.is_empty() {
                c.key = random_key();
            }
        })
    }

    /// Off, with no key, as on a first run. Nothing is saved: the files are gone, and a key from the environment stays.
    fn reset(&self) -> Config {
        let mut c = self.config.lock().unwrap();
        if !self.from_env {
            *c = Config::default();
            self.serving.send_replace(None);
        }
        c.clone()
    }

    fn new_key(&self) -> Config {
        self.change(|c| c.key = random_key())
    }

    fn change(&self, edit: impl FnOnce(&mut Config)) -> Config {
        let mut c = self.config.lock().unwrap();
        edit(&mut c);
        if !self.from_env {
            save(&self.dir, &c);
        }
        self.serving.send_replace(c.enabled.then(|| c.key.clone()));
        c.clone()
    }
}

/// The switch and key, as the settings page changes them.
#[derive(Clone)]
pub(crate) struct Handle {
    switch: Switch,
    weak: slint::Weak<AppWindow>,
}

impl Handle {
    pub(crate) fn toggle(&self) {
        show(&self.weak, &self.switch.toggle());
    }

    pub(crate) fn reset(&self) {
        show(&self.weak, &self.switch.reset());
    }

    pub(crate) fn new_key(&self) {
        show(&self.weak, &self.switch.new_key());
    }
}

fn show(weak: &slint::Weak<AppWindow>, c: &Config) {
    let (on, key) = (c.enabled, c.key.clone());
    let (ip, web, shell) = (lan_ip(), crate::webconfig::PORT, r3ctl::PORT);
    let _ = weak.upgrade_in_event_loop(move |app| {
        let g = app.global::<Configurator>();
        g.set_on(on);
        g.set_key(key.as_str().into());
        g.set_address(format!("{ip}:{web}").as_str().into());
        g.set_shell_address(format!("{ip}:{shell}").as_str().into());
        let link = format!("http://{ip}:{web}/#key={key}");
        g.set_qr(if on { crate::view::qr::image(&link, QR_SIZE).unwrap_or_default() } else { slint::Image::default() });
    });
}

/// Starts the servers' thread; they listen only while switched on.
pub(crate) fn start(weak: slint::Weak<AppWindow>, actions: mpsc::UnboundedSender<UiAction>) -> Handle {
    let switch = Switch::new(data_dir(), std::env::var(KEY_ENV).ok());
    show(&weak, &switch.config.lock().unwrap());
    let handle = Handle { switch, weak: weak.clone() };
    let (remote, web) = (handle.switch.serving.subscribe(), handle.switch.serving.subscribe());
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => return tracing::error!("configurator: {e}"),
        };
        rt.block_on(async {
            tokio::join!(
                crate::remote_control::server::run(remote, r3ctl::PORT, weak, actions.clone()),
                crate::webconfig::server::run(web, crate::webconfig::PORT, actions),
            );
        });
    });
    handle
}

/// This remote's address on the network: the route out picks it, without sending anything.
fn lan_ip() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").and_then(|()| s.local_addr()))
        .map_or_else(|_| "127.0.0.1".to_string(), |a| a.ip().to_string())
}

/// Loopback, link-local or a private range: never an address from the internet.
pub(crate) fn local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unicast_link_local() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_private() || v4.is_loopback()),
    }
}

/// Wrong keys counted across both servers, so trying the other port is no second chance.
#[derive(Default)]
struct Lockout {
    misses: AtomicU32,
    until: Mutex<Option<Instant>>,
}

static LOCKOUT_STATE: Lockout = Lockout { misses: AtomicU32::new(0), until: Mutex::new(None) };

impl Lockout {
    fn locked(&self, now: Instant) -> bool {
        self.until.lock().unwrap().is_some_and(|until| now < until)
    }

    /// Whether this miss locked it.
    fn missed(&self, now: Instant) -> bool {
        if self.misses.fetch_add(1, Ordering::SeqCst) + 1 < MISSES_ALLOWED {
            return false;
        }
        self.misses.store(0, Ordering::SeqCst);
        *self.until.lock().unwrap() = Some(now + LOCKOUT);
        true
    }

    fn cleared(&self) {
        self.misses.store(0, Ordering::SeqCst);
    }
}

pub(crate) fn locked() -> bool {
    LOCKOUT_STATE.locked(Instant::now())
}

pub(crate) fn missed() {
    if LOCKOUT_STATE.missed(Instant::now()) {
        tracing::warn!("configurator: too many wrong keys, locked for {}s", LOCKOUT.as_secs());
    }
}

pub(crate) fn cleared() {
    LOCKOUT_STATE.cleared();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpStream;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("r3cui-configurator-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_old_remote_control_file_is_carried_over() {
        let dir = temp_dir("migrate");
        std::fs::write(dir.join(LEGACY_FILE), r#"{"enabled":true,"key":"ABCDE-FGHJK"}"#).unwrap();
        let switch = Switch::new(dir.clone(), None);
        assert_eq!(*switch.config.lock().unwrap(), Config { enabled: true, key: "ABCDE-FGHJK".into() });
        assert_eq!(switch.serving.borrow().as_deref(), Some("ABCDE-FGHJK"), "still on after the update");
        std::fs::remove_file(dir.join(LEGACY_FILE)).unwrap();
        assert_eq!(load(&dir).key, "ABCDE-FGHJK", "now kept in its own file");
    }

    #[test]
    fn the_new_file_wins_over_the_old_one() {
        let dir = temp_dir("wins");
        std::fs::write(dir.join(LEGACY_FILE), r#"{"enabled":true,"key":"OLD"}"#).unwrap();
        std::fs::write(dir.join(FILE), r#"{"enabled":false,"key":"NEW"}"#).unwrap();
        assert_eq!(load(&dir), Config { enabled: false, key: "NEW".into() });
    }

    #[test]
    fn it_stays_as_left_across_restarts() {
        let dir = temp_dir("persist");
        let switch = Switch::new(dir.clone(), None);
        assert_eq!(*switch.serving.borrow(), None, "off on a fresh install");
        let key = switch.toggle().key;
        assert_eq!(key.len(), KEY_LEN + 1);
        assert_eq!(Switch::new(dir.clone(), None).serving.borrow().as_deref(), Some(key.as_str()));
        switch.toggle();
        assert_eq!(*Switch::new(dir, None).serving.borrow(), None);
    }

    #[test]
    fn a_key_from_the_environment_is_not_saved() {
        let dir = temp_dir("env");
        let switch = Switch::new(dir.clone(), Some("TESTKEY".into()));
        assert_eq!(switch.serving.borrow().as_deref(), Some("TESTKEY"));
        switch.new_key();
        assert!(!dir.join(FILE).exists());
        assert_eq!(*Switch::new(dir, None).serving.borrow(), None);
    }

    #[test]
    fn a_typed_key_is_forgiven_its_dash_spaces_and_case() {
        assert!(same_key("abcde-fghjk", "ABCDE-FGHJK"));
        assert!(same_key(" abcde fghjk ", "ABCDE-FGHJK"));
        assert!(same_key("ABCDEFGHJK", "ABCDE-FGHJK"));
        assert!(!same_key("ABCDE-FGHJM", "ABCDE-FGHJK"));
        assert!(!same_key("", "ABCDE-FGHJK"));
    }

    #[test]
    fn five_wrong_keys_lock_it_for_a_minute() {
        let (l, t) = (Lockout::default(), Instant::now());
        for _ in 0..MISSES_ALLOWED - 1 {
            assert!(!l.missed(t));
        }
        assert!(!l.locked(t));
        assert!(l.missed(t));
        assert!(l.locked(t));
        assert!(!l.locked(t + LOCKOUT));
    }

    async fn listening(port: u16) -> bool {
        TcpStream::connect(("127.0.0.1", port)).await.is_ok()
    }

    async fn settle(listen: bool, port: u16) {
        for _ in 0..50 {
            if listening(port).await == listen {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("port {port} never {}", if listen { "opened" } else { "closed" });
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[tokio::test]
    async fn both_servers_listen_exactly_while_it_is_on() {
        let (shell, web) = (free_port(), free_port());
        let (serving, _) = watch::channel(None);
        let (actions, _kept) = mpsc::unbounded_channel();
        tokio::spawn(crate::remote_control::server::run(serving.subscribe(), shell, slint::Weak::default(), actions.clone()));
        tokio::spawn(crate::webconfig::server::run(serving.subscribe(), web, actions));
        settle(false, shell).await;
        settle(false, web).await;
        serving.send_replace(Some("ABCDE-FGHJK".into()));
        settle(true, shell).await;
        settle(true, web).await;
        serving.send_replace(None);
        settle(false, shell).await;
        settle(false, web).await;
    }
}
