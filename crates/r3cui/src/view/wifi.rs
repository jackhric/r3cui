//! The Wi-Fi pages' lists, as the window wants them: the Connect page's two sections and the details page's actions.

use crate::remote::wifi::{LinkInfo, Network};
use crate::{Choice, WifiRow};

const SAVED: &str = "SAVED";
const NEARBY: &str = "NEARBY";
const DISCONNECT: &str = "Disconnect";
const FORGET: &str = "Forget this network";

/// A network on the Connect page, and the caption that starts its section.
#[derive(Debug, PartialEq)]
pub(crate) struct Entry<'a> {
    pub(crate) network: &'a Network,
    pub(crate) head: &'static str,
    /// How many sections have started by this row, its own included.
    pub(crate) section: i32,
}

/// The saved networks, then the others in range. Captions only tell the two apart, so a list with no saved network has
/// none.
pub(crate) fn entries<'a>(saved: &'a [Network], nearby: &'a [Network]) -> Vec<Entry<'a>> {
    let sectioned = !saved.is_empty();
    let section = |first: bool, number: i32, head: &'static str| if sectioned { (if first { head } else { "" }, number) } else { ("", 0) };
    let mut out = Vec::new();
    for (i, network) in saved.iter().enumerate() {
        let (head, section) = section(i == 0, 1, SAVED);
        out.push(Entry { network, head, section });
    }
    for (i, network) in nearby.iter().enumerate() {
        let (head, section) = section(i == 0, 2, NEARBY);
        out.push(Entry { network, head, section });
    }
    out
}

pub(crate) fn wifi_row(n: &Network) -> WifiRow {
    WifiRow {
        ssid: (&n.ssid).into(),
        ssid_hex: (&n.hex).into(),
        saved: n.id.is_some(),
        id: n.id.unwrap_or_default() as i32,
        in_range: n.in_range,
        secured: n.secured,
        bars: n.bars,
        connected: n.connected,
    }
}

pub(crate) fn network_choice(e: &Entry) -> Choice {
    let n = e.network;
    Choice {
        label: (&n.ssid).into(),
        checked: n.connected,
        // A saved network opens a page of its own, the one connected its details.
        chevron: n.id.is_some() && !n.connected,
        locked: n.secured,
        bars: n.bars,
        dimmed: !n.in_range,
        head: e.head.into(),
        section: e.section,
        ..Default::default()
    }
}

/// The connection details: its lines, how many they are, then Disconnect and, when the network is saved, Forget.
pub(crate) fn details(link: Option<&LinkInfo>, saved: bool) -> (Vec<Choice>, i32) {
    let Some(link) = link else { return (Vec::new(), 0) };
    let mut rows: Vec<Choice> = link.details().into_iter().map(|d| Choice { label: d.label.into(), value: d.value.into(), bars: d.bars, ..Default::default() }).collect();
    let info = rows.len() as i32;
    rows.push(Choice { label: DISCONNECT.into(), ..Default::default() });
    if saved {
        rows.push(Choice { label: FORGET.into(), danger: true, ..Default::default() });
    }
    (rows, info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ssid: &str, id: Option<i64>, in_range: bool, connected: bool) -> Network {
        Network { ssid: ssid.into(), hex: String::new(), secured: true, bars: if in_range { 3 } else { 0 }, connected, id, in_range }
    }

    #[test]
    fn saved_networks_come_first_each_section_under_a_caption() {
        let saved = [net("Home", Some(0), true, true), net("Office", Some(1), false, false)];
        let nearby = [net("Guest", None, true, false), net("Shop", None, true, false)];
        let heads: Vec<_> = entries(&saved, &nearby).iter().map(|e| (e.network.ssid.as_str(), e.head, e.section)).collect();
        assert_eq!(heads, [("Home", "SAVED", 1), ("Office", "", 1), ("Guest", "NEARBY", 2), ("Shop", "", 2)]);
    }

    #[test]
    fn without_saved_networks_there_are_no_captions() {
        let nearby = [net("Guest", None, true, false)];
        assert_eq!(entries(&[], &nearby).iter().map(|e| (e.head, e.section)).collect::<Vec<_>>(), [("", 0)]);
        let saved = [net("Home", Some(0), true, false)];
        assert_eq!(entries(&saved, &[]).len(), 1, "and a saved list alone has just the one");
    }

    #[test]
    fn a_saved_network_out_of_range_is_dimmed_and_opens_a_page() {
        let (home, office, guest) = (net("Home", Some(0), true, true), net("Office", Some(1), false, false), net("Guest", None, true, false));
        let choice = |n: &Network| network_choice(&Entry { network: n, head: "", section: 0 });
        assert!(choice(&home).checked && !choice(&home).chevron, "the connected one is ticked");
        assert!(choice(&office).dimmed && choice(&office).chevron);
        assert!(!choice(&guest).dimmed && !choice(&guest).chevron);
        let row = wifi_row(&office);
        assert!(row.saved && row.id == 1 && !row.in_range);
        assert!(!wifi_row(&guest).saved);
    }

    #[test]
    fn the_details_end_in_the_actions() {
        let link = LinkInfo { rssi: Some(-51), ip: "10.0.0.2".into(), mac: "AA:BB".into(), dns: String::new() };
        let (rows, info) = details(Some(&link), true);
        let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!((labels, info), (vec!["Signal", "IP address", "MAC address", "Disconnect", "Forget this network"], 3));
        assert!(rows.last().unwrap().danger);
        assert_eq!(details(Some(&link), false).0.len(), 4, "no Forget for a network that is not saved");
        assert_eq!(details(None, true), (Vec::new(), 0));
    }
}
