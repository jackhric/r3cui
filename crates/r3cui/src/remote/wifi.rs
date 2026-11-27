//! The remote's Wi-Fi: the network it's on, what a scan finds, the preferred band, and joining a network. The core
//! does the work; this keeps what it last said and turns its events into what the screen shows.

use crate::coreapi::messages;
use crate::coreapi::{WifiChange, WifiEvent};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a join may take before it counts as failed.
const JOIN_TIMEOUT: Duration = Duration::from_secs(45);
/// The core does not report the DNS server, so it is read from here.
const RESOLV_CONF: &str = "/etc/resolv.conf";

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
    /// A join in progress: the network id once the core has given one, and when it started.
    joining: Option<(Option<i64>, Instant)>,
}

/// What a Wi-Fi event means for the screen.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Response {
    /// A join in progress has finished, and whether it worked.
    pub(crate) joined: Option<bool>,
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
        let joined = self.joining.and_then(|(ours, _)| match w.event {
            WifiEvent::Connected => Some(true),
            WifiEvent::WrongKey => Some(false),
            // A NETWORK_NOT_FOUND without our id is only a scan notice, not the outcome.
            WifiEvent::NetworkNotFound if w.id.is_some() && w.id == ours => Some(false),
            _ => None,
        });
        let refresh = matches!(w.event, WifiEvent::ScanCompleted | WifiEvent::Connected | WifiEvent::Disconnected);
        Response { joined, refresh }
    }

    pub(crate) fn join_timed_out(&self) -> bool {
        self.joining.is_some_and(|(_, since)| since.elapsed() > JOIN_TIMEOUT)
    }

    /// The join is over; whether one was in progress.
    pub(crate) fn end_join(&mut self) -> bool {
        self.joining.take().is_some()
    }

    /// Ask the core to join a network: by its raw name from a scan when there is one. Whether the core took it.
    pub(crate) async fn join(&mut self, core: &crate::coreapi::Core, ssid: &str, hex: &str, password: &str) -> bool {
        let mut network = if hex.is_empty() { json!({ "ssid": ssid }) } else { json!({ "ssid_hex": hex }) };
        if !password.is_empty() {
            network["password"] = json!(password);
        }
        self.begin_join();
        match core.request(messages::ADD_WIFI_NETWORK, network).await {
            Ok(r) if r.is_ok() => {
                self.joining = Some((r.data.get("id").and_then(Value::as_i64), Instant::now()));
                true
            }
            other => {
                tracing::warn!("joining {ssid} could not start: {other:?}");
                false
            }
        }
    }

    pub(crate) fn begin_join(&mut self) {
        self.joining = Some((None, Instant::now()));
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

    #[test]
    fn join_outcomes() {
        let mut w = Wifi::default();
        let ev = |event, id| WifiChange { event, id };
        assert_eq!(w.on_event(&ev(WifiEvent::Connected, None)), Response { joined: None, refresh: true }, "no join in progress");
        w.joining = Some((Some(4), Instant::now()));
        assert_eq!(w.on_event(&ev(WifiEvent::NetworkNotFound, None)).joined, None, "a scan notice");
        assert_eq!(w.on_event(&ev(WifiEvent::NetworkNotFound, Some(4))).joined, Some(false));
        assert_eq!(w.on_event(&ev(WifiEvent::WrongKey, None)).joined, Some(false));
        assert!(w.end_join() && !w.end_join());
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
