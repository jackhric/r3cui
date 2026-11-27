//! The remote's Wi-Fi: the network it's on, what a scan finds, the preferred band, and joining a network. The core
//! does the work; this keeps what it last said and turns its events into what the screen shows.

use crate::coreapi::messages;
use crate::coreapi::{WifiChange, WifiEvent};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a join may take before it counts as failed.
const JOIN_TIMEOUT: Duration = Duration::from_secs(20);
/// The core does not report the DNS server, so it is read from here.
const RESOLV_CONF: &str = "/etc/resolv.conf";
/// The status the core reports once the remote is on a network.
const WPA_COMPLETED: &str = "COMPLETED";

#[derive(Default)]
pub(crate) struct Wifi {
    /// The network the remote is on; empty when disconnected.
    pub(crate) ssid: String,
    pub(crate) networks: Vec<Network>,
    /// The link the remote is on; `None` when disconnected.
    pub(crate) link: Option<LinkInfo>,
    /// "a" (5 GHz) or "b" (2.4 GHz); empty when the core doesn't say.
    pub(crate) band: String,
    pub(crate) scanning: bool,
    attempt: Option<Attempt>,
    /// The last join asked for, so Try again needs no keyboard.
    pub(crate) last: Option<Request>,
}

/// How a join ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Joined,
    WrongPassword,
    NotFound,
    TimedOut,
    /// The core would not even start it.
    Failed,
}

/// A network to join: by its raw name from a scan when there is one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Request {
    pub(crate) ssid: String,
    pub(crate) hex: String,
    /// Empty for an open network.
    pub(crate) password: String,
}

/// A join in progress.
#[derive(Debug, PartialEq)]
pub(crate) struct Attempt {
    ssid: String,
    /// The id the core gave the network; events about the attempt carry it.
    id: Option<i64>,
    /// The attempt saved the network, so a failed or cancelled one takes it away again. A network saved before stays.
    created: bool,
    since: Instant,
}

impl Attempt {
    fn new(ssid: &str, now: Instant) -> Self {
        Self { ssid: ssid.to_string(), id: None, created: false, since: now }
    }

    /// What a Wi-Fi event says of the attempt. Only events with its own id count: a NETWORK_NOT_FOUND without one is a
    /// scan notice, and CONNECTED says nothing of which network (see `is_joined`).
    fn judge(&self, w: &WifiChange) -> Option<Outcome> {
        if self.id.is_none() || w.id != self.id {
            return None;
        }
        match w.event {
            WifiEvent::WrongKey => Some(Outcome::WrongPassword),
            WifiEvent::NetworkNotFound => Some(Outcome::NotFound),
            _ => None,
        }
    }

    /// Whether the core's status shows the remote on the network being joined: a fallback to the old one is not.
    fn is_joined(&self, status: &Value) -> bool {
        if status.get("wpa_state").and_then(Value::as_str) != Some(WPA_COMPLETED) {
            return false;
        }
        match (status.get("id").and_then(Value::as_i64), self.id) {
            (Some(on), Some(ours)) => on == ours,
            _ => status.get("ssid").and_then(Value::as_str) == Some(self.ssid.as_str()),
        }
    }

    fn timed_out(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) > JOIN_TIMEOUT
    }

    /// The saved network to remove now that the attempt is over without joining.
    pub(crate) fn to_forget(&self) -> Option<i64> {
        self.id.filter(|_| self.created)
    }
}

/// What a Wi-Fi event means for the screen.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Response {
    /// A join in progress has ended without a status check.
    pub(crate) outcome: Option<Outcome>,
    /// A join may have worked: the status says whether.
    pub(crate) check: bool,
    /// The network list is worth fetching again.
    pub(crate) refresh: bool,
}

impl Wifi {
    pub(crate) async fn load(core: &crate::coreapi::Core) -> Self {
        let (found, band) = tokio::join!(scan(core), band(core));
        Self::new(found, band)
    }

    pub(crate) fn new(found: Found, band: String) -> Self {
        let mut wifi = Self { band, ..Self::default() };
        wifi.found(found);
        wifi
    }

    /// The results of a fetch.
    pub(crate) fn found(&mut self, found: Found) {
        let Found { ssid, networks, link } = found;
        (self.ssid, self.networks, self.link, self.scanning) = (ssid, networks, link, false);
    }

    pub(crate) fn on_event(&self, w: &WifiChange) -> Response {
        let outcome = self.attempt.as_ref().and_then(|a| a.judge(w));
        let check = self.attempt.is_some() && w.event == WifiEvent::Connected;
        let refresh = matches!(w.event, WifiEvent::ScanCompleted | WifiEvent::Connected | WifiEvent::Disconnected);
        Response { outcome, check, refresh }
    }

    /// The core's status, asked for after a CONNECTED event: whether it shows the join worked.
    pub(crate) fn joined_by(&self, status: &Value) -> bool {
        self.attempt.as_ref().is_some_and(|a| a.is_joined(status))
    }

    pub(crate) fn join_timed_out(&self, now: Instant) -> bool {
        self.attempt.as_ref().is_some_and(|a| a.timed_out(now))
    }

    /// The join is over: the attempt, if one was in progress.
    pub(crate) fn end_join(&mut self) -> Option<Attempt> {
        self.attempt.take()
    }

    /// Ask the core to join a network. Whether the core took it.
    pub(crate) async fn join(&mut self, core: &crate::coreapi::Core, request: Request) -> bool {
        let mut network = if request.hex.is_empty() { json!({ "ssid": request.ssid }) } else { json!({ "ssid_hex": request.hex }) };
        if !request.password.is_empty() {
            network["password"] = json!(request.password);
        }
        let ssid = request.ssid.clone();
        self.begin_join(request);
        // The core hands back the id of a network it has saved already, so what was saved before is told apart here.
        let saved = saved_ids(core).await;
        match core.request(messages::ADD_WIFI_NETWORK, network).await {
            Ok(r) if r.is_ok() => {
                let id = r.data.get("id").and_then(Value::as_i64);
                if let Some(attempt) = &mut self.attempt {
                    attempt.id = id;
                    attempt.created = id.is_some_and(|id| !saved.contains(&id));
                }
                true
            }
            other => {
                tracing::warn!("joining {ssid} could not start: {other:?}");
                false
            }
        }
    }

    pub(crate) fn begin_join(&mut self, request: Request) {
        self.attempt = Some(Attempt::new(&request.ssid, Instant::now()));
        self.last = Some(request);
    }

    /// Switch the preferred band to the other one.
    pub(crate) async fn toggle_band(&mut self, core: &crate::coreapi::Core) {
        let next = match self.band.as_str() {
            "a" => "b",
            "b" => "a",
            _ => return,
        };
        match core.request(messages::SET_NETWORK_CFG, json!({ "wifi": { "band": next } })).await {
            Ok(r) if r.is_ok() => {
                tracing::info!("wifi band now {next}");
                self.band = r.data.pointer("/wifi/band").and_then(Value::as_str).unwrap_or(next).to_string();
            }
            other => tracing::warn!("set_network_cfg band {next}: {other:?}"),
        }
    }

    pub(crate) fn start_scan(&mut self, core: &crate::coreapi::Core) {
        self.scanning = true;
        let core = core.clone();
        tokio::spawn(async move {
            let _ = core.request(messages::WIFI_SCAN_START, json!({})).await;
        });
    }
}

/// How many networks the Connect page lists; a longer list scrolls.
const MAX_NETWORKS: usize = 8;

/// What a fetch of the Wi-Fi found.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Found {
    /// The connected network's name; empty when disconnected.
    pub(crate) ssid: String,
    pub(crate) networks: Vec<Network>,
    pub(crate) link: Option<LinkInfo>,
}

/// The link to the network the remote is on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkInfo {
    /// Signal strength in dBm.
    pub rssi: Option<i64>,
    pub ip: String,
    /// The remote's own hardware address.
    pub mac: String,
    /// Empty when unknown.
    pub dns: String,
}

/// One line of the connection details.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub label: &'static str,
    pub value: String,
    /// Wi-Fi strength, 1 to 4; 0 for none.
    pub bars: i32,
}

impl LinkInfo {
    /// What `get_wifi_status` reports of the link; the DNS server comes from elsewhere.
    pub(crate) fn from_status(status: &Value) -> Self {
        let text = |key: &str| status.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        Self { rssi: status.get("rssi").and_then(Value::as_i64), ip: text("ip_address"), mac: text("address"), dns: String::new() }
    }

    pub(crate) fn bars(&self) -> i32 {
        self.rssi.map_or(0, bars)
    }

    /// The lines of the details page: what is not known is left out.
    pub(crate) fn details(&self) -> Vec<Detail> {
        let mut lines = Vec::new();
        if let Some(rssi) = self.rssi {
            lines.push(Detail { label: "Signal", value: format!("−{} dBm", rssi.abs()), bars: bars(rssi) });
        }
        for (label, value) in [("IP address", &self.ip), ("DNS server", &self.dns), ("MAC address", &self.mac)] {
            if !value.is_empty() {
                lines.push(Detail { label, value: value.clone(), bars: 0 });
            }
        }
        lines
    }
}

/// The first `nameserver` of a resolv.conf.
fn first_nameserver(conf: &str) -> Option<String> {
    conf.lines().filter_map(|line| line.trim().strip_prefix("nameserver")).find_map(|rest| rest.split_whitespace().next().map(String::from))
}

async fn dns() -> String {
    static EXPLAINED: AtomicBool = AtomicBool::new(false);
    let why = match tokio::fs::read_to_string(RESOLV_CONF).await {
        Ok(conf) => match first_nameserver(&conf) {
            Some(address) => return address,
            None => "names no nameserver".to_string(),
        },
        Err(e) => format!("cannot be read: {e}"),
    };
    if !EXPLAINED.swap(true, Ordering::Relaxed) {
        tracing::info!("no DNS server on the connection details: {RESOLV_CONF} {why}");
    }
    String::new()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub ssid: String,
    /// The SSID's raw bytes, hex encoded: what the core wants when joining from a scan result.
    pub hex: String,
    pub secured: bool,
    /// 1 to 4
    pub bars: i32,
    pub connected: bool,
}

fn bars(dbm: i64) -> i32 {
    match dbm {
        d if d >= -55 => 4,
        d if d >= -67 => 3,
        d if d >= -78 => 2,
        _ => 1,
    }
}

/// The network the remote is on, the link to it, and what the last scan found.
pub(crate) async fn scan(core: &crate::coreapi::Core) -> Found {
    // The simulator has no Wi-Fi; previews of it can name a network to show as joined.
    #[cfg(feature = "preview")]
    if let Ok(ssid) = std::env::var("UC_PREVIEW_WIFI") {
        return Found { networks: demo_networks(&ssid), ssid, link: None };
    }
    let (status, scan) = tokio::join!(core.fetch(messages::GET_WIFI_STATUS), core.fetch(messages::GET_WIFI_SCAN_STATUS));
    let field = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let connected = status.as_ref().filter(|s| field(s, "wpa_state") == "COMPLETED");
    let ssid = connected.map(|s| field(s, "ssid")).unwrap_or_default();

    let mut best: HashMap<String, (i64, Network)> = HashMap::new();
    let mut consider = |ap: &Value| {
        let name = field(ap, "ssid");
        let level = ap.get("signal_level").or_else(|| ap.get("rssi")).and_then(Value::as_i64).unwrap_or(-90);
        if name.is_empty() || best.get(&name).is_some_and(|(seen, _)| *seen >= level) {
            return;
        }
        let secured = ap.get("security").and_then(Value::as_str).is_none_or(|s| s != "OPEN");
        let net = Network { connected: name == ssid, hex: field(ap, "ssid_hex"), secured, bars: bars(level), ssid: name.clone() };
        best.insert(name, (level, net));
    };
    for ap in scan.as_ref().and_then(|s| s.get("scan")).and_then(Value::as_array).into_iter().flatten() {
        consider(ap);
    }
    // A scan can miss the network we are on; the status report still describes it.
    if let Some(s) = connected {
        consider(s);
    }

    let mut found: Vec<(i64, Network)> = best.into_values().collect();
    found.sort_by(|a, b| b.1.connected.cmp(&a.1.connected).then(b.0.cmp(&a.0)));
    let link = match connected {
        Some(status) => Some(LinkInfo { dns: dns().await, ..LinkInfo::from_status(status) }),
        None => None,
    };
    Found { ssid, networks: found.into_iter().take(MAX_NETWORKS).map(|(_, n)| n).collect(), link }
}

#[cfg(feature = "demo")]
pub fn demo_networks(connected: &str) -> Vec<Network> {
    let mut found: Vec<Network> = crate::app::demo::data::WIFI
        .into_iter()
        .map(|(ssid, bars, secured)| Network { ssid: ssid.into(), hex: String::new(), secured, bars, connected: ssid == connected })
        .collect();
    found.sort_by_key(|n| !n.connected);
    found
}

/// The ids of the networks the core has saved.
async fn saved_ids(core: &crate::coreapi::Core) -> Vec<i64> {
    let saved = core.fetch(messages::GET_ALL_WIFI_NETWORKS).await;
    saved.as_ref().and_then(Value::as_array).into_iter().flatten().filter_map(|n| n.get("id").and_then(Value::as_i64)).collect()
}

/// Take a network the attempt saved away again.
pub(crate) fn forget(core: &crate::coreapi::Core, id: i64) {
    let core = core.clone();
    tokio::spawn(async move {
        if let Err(e) = core.request(messages::DEL_WIFI_NETWORK, json!({ "id": id })).await {
            tracing::warn!("removing the saved network {id}: {e:#}");
        }
    });
}

/// The preferred Wi-Fi band ("a" or "b"), or empty when the core does not say.
async fn band(core: &crate::coreapi::Core) -> String {
    core.request(messages::GET_NETWORK_CFG, json!({}))
        .await
        .ok()
        .and_then(|r| r.data.pointer("/wifi/band").and_then(Value::as_str).map(String::from))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt(id: Option<i64>) -> Attempt {
        Attempt { ssid: "Home".into(), id, created: true, since: Instant::now() }
    }

    fn ev(event: WifiEvent, id: Option<i64>) -> WifiChange {
        WifiChange { event, id }
    }

    fn joining(id: Option<i64>) -> Wifi {
        Wifi { attempt: Some(attempt(id)), ..Wifi::default() }
    }

    #[test]
    fn events_decide_only_for_the_attempts_own_network() {
        let w = joining(Some(4));
        assert_eq!(w.on_event(&ev(WifiEvent::WrongKey, Some(4))).outcome, Some(Outcome::WrongPassword));
        assert_eq!(w.on_event(&ev(WifiEvent::NetworkNotFound, Some(4))).outcome, Some(Outcome::NotFound));
        assert_eq!(w.on_event(&ev(WifiEvent::NetworkNotFound, None)).outcome, None, "a scan notice");
        assert_eq!(w.on_event(&ev(WifiEvent::WrongKey, Some(9))).outcome, None, "another network");
        assert_eq!(w.on_event(&ev(WifiEvent::WrongKey, None)).outcome, None);
        assert_eq!(joining(None).on_event(&ev(WifiEvent::WrongKey, Some(4))).outcome, None, "before the core named the network");
    }

    #[test]
    fn a_connection_is_checked_not_believed() {
        let w = joining(Some(4));
        let connected = w.on_event(&ev(WifiEvent::Connected, None));
        assert_eq!(connected, Response { outcome: None, check: true, refresh: true });
        assert_eq!(Wifi::default().on_event(&ev(WifiEvent::Connected, None)), Response { outcome: None, check: false, refresh: true }, "no join in progress");
        assert_eq!(w.on_event(&ev(WifiEvent::ScanCompleted, None)), Response { outcome: None, check: false, refresh: true });
    }

    #[test]
    fn the_status_says_which_network_the_remote_is_on() {
        let a = attempt(Some(4));
        assert!(a.is_joined(&json!({ "wpa_state": "COMPLETED", "id": 4, "ssid": "Home" })));
        assert!(!a.is_joined(&json!({ "wpa_state": "COMPLETED", "id": 1, "ssid": "Old" })), "a fallback to the old network");
        assert!(!a.is_joined(&json!({ "wpa_state": "ASSOCIATING", "id": 4, "ssid": "Home" })), "not there yet");
        assert!(a.is_joined(&json!({ "wpa_state": "COMPLETED", "ssid": "Home" })), "by name when the status has no id");
        assert!(!a.is_joined(&json!({ "wpa_state": "COMPLETED", "ssid": "Old" })));
        assert!(!a.is_joined(&json!({})));
    }

    #[test]
    fn a_join_times_out_after_twenty_seconds() {
        let a = attempt(Some(4));
        assert!(!a.timed_out(a.since + JOIN_TIMEOUT));
        assert!(a.timed_out(a.since + JOIN_TIMEOUT + Duration::from_millis(1)));
        assert!(!a.timed_out(a.since), "and not before it began");
    }

    #[test]
    fn only_a_network_the_attempt_saved_is_forgotten() {
        assert_eq!(attempt(Some(4)).to_forget(), Some(4));
        assert_eq!(Attempt { created: false, ..attempt(Some(4)) }.to_forget(), None);
        assert_eq!(attempt(None).to_forget(), None);
        let mut w = joining(Some(4));
        assert!(w.end_join().is_some() && w.end_join().is_none());
    }

    fn request(ssid: &str) -> Request {
        Request { ssid: ssid.into(), hex: String::new(), password: "hunter22".into() }
    }

    async fn core() -> (r3cui_sdk::ws::testing::FakeServer<Value>, crate::coreapi::testing::Shared, crate::coreapi::Core) {
        let (server, state) = crate::coreapi::testing::FakeCore::start("t").await;
        let cfg = crate::coreapi::Config { url: format!("ws://{}", server.addr()), token: "t".into(), basic_auth: None };
        let (core, events) = crate::coreapi::connect(cfg).await.unwrap();
        // The events only need to be kept from closing the connection.
        std::mem::forget(events);
        (server, state, core)
    }

    #[tokio::test]
    async fn a_join_saves_the_network_and_a_failed_one_takes_it_away() {
        let (_server, state, core) = core().await;
        let mut w = Wifi::default();
        assert!(w.join(&core, request("Home")).await);
        let attempt = w.end_join().unwrap();
        assert_eq!(state.lock().unwrap().wifi_saved, [(0, "Home".to_string())]);
        assert_eq!(attempt.to_forget(), Some(0));
        forget(&core, 0);
        for _ in 0..50 {
            if state.lock().unwrap().wifi_saved.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(state.lock().unwrap().wifi_saved.is_empty());
    }

    #[tokio::test]
    async fn a_network_saved_before_stays() {
        let (_server, state, core) = core().await;
        state.lock().unwrap().wifi_saved.push((7, "Home".into()));
        let mut w = Wifi::default();
        assert!(w.join(&core, request("Home")).await);
        let attempt = w.end_join().unwrap();
        assert_eq!((attempt.id, attempt.to_forget()), (Some(7), None));
        assert_eq!(w.last, Some(request("Home")));
    }

    #[test]
    fn link_from_status() {
        let status = json!({ "ssid": "HomeNetwork", "wpa_state": "COMPLETED", "rssi": -51, "ip_address": "192.168.1.40", "address": "4C:11:AE:12:34:56" });
        let link = LinkInfo::from_status(&status);
        assert_eq!(link, LinkInfo { rssi: Some(-51), ip: "192.168.1.40".into(), mac: "4C:11:AE:12:34:56".into(), dns: String::new() });
        assert_eq!(link.bars(), 4);
        assert_eq!(LinkInfo::from_status(&json!({})), LinkInfo::default());
        assert_eq!(LinkInfo::default().bars(), 0);
    }

    #[test]
    fn details_leave_out_the_unknown() {
        let mut link = LinkInfo { rssi: Some(-72), ip: "10.0.0.5".into(), mac: "AA:BB".into(), dns: String::new() };
        let labels = |l: &LinkInfo| l.details().iter().map(|d| d.label).collect::<Vec<_>>();
        assert_eq!(labels(&link), ["Signal", "IP address", "MAC address"]);
        assert_eq!(link.details()[0], Detail { label: "Signal", value: "−72 dBm".into(), bars: 2 });
        link.dns = "10.0.0.1".into();
        assert_eq!(labels(&link), ["Signal", "IP address", "DNS server", "MAC address"]);
        assert!(LinkInfo::default().details().is_empty());
    }

    #[test]
    fn nameservers() {
        let conf = "# generated\nsearch lan\n  nameserver 192.168.1.1 \nnameserver 8.8.8.8\n";
        assert_eq!(first_nameserver(conf).as_deref(), Some("192.168.1.1"));
        assert_eq!(first_nameserver("search lan\n; nameserver 1.1.1.1\nnameserver\n"), None);
        assert_eq!(first_nameserver(""), None);
    }
}
