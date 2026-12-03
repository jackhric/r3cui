//! The demo: the real session, with the Demo driver (`integration`) in every slot and a made-up remote in place of
//! the core, so there is nothing to connect to. The made-up data itself is `data`.

pub(crate) mod data;
pub(crate) mod integration;
pub(crate) mod software;
pub(crate) mod voice;

use crate::app::session::{serve, Frontend};
use crate::app::{Later, UiAction};
use crate::art::{backdrop_pixels, poster_pixels, vibrant};
use crate::remote::link::Link;
use crate::remote::system::System;
use crate::remote::wifi::{demo_found, Found, LinkInfo, Outcome, Saved, SavedState, Wifi};
use crate::view::set_poster_accent;
use crate::{AppWindow, Playback};
use crate::app::demo::data::{WIFI, WIFI_BAND, WIFI_DNS, WIFI_HOME, WIFI_IP, WIFI_MAC, WIFI_RSSI, WIFI_SAVED};
use slint::ComponentHandle;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

/// How long the made-up Wi-Fi takes to settle after a scan or a band switch.
pub(crate) const WIFI_SETTLE: Duration = Duration::from_millis(1400);
const JOIN_TIME: Duration = Duration::from_millis(1800);

pub(crate) fn apply_demo_settings(app: &AppWindow) {
    // Artwork for the demo's film, from local files, so previews show the real layout.
    let art = |var: &str| image::open(std::env::var_os(var)?).map_err(|e| tracing::warn!("{var}: {e}")).ok();
    let poster = art("UC_DEMO_POSTER");
    app.global::<Playback>().set_demo_poster(poster.is_none());
    if let Some(p) = &poster {
        app.global::<Playback>().set_poster(slint::Image::from_rgba8(poster_pixels(p)));
        set_poster_accent(app, vibrant::accent(p));
    }
    if let Some(b) = art("UC_DEMO_FANART").or(poster) {
        app.global::<Playback>().set_backdrop(slint::Image::from_rgba8(backdrop_pixels(&b)));
    }
    crate::remote::power_saving::apply(app, Some(data::POWER_SAVING));
}

/// The made-up remote: its Wi-Fi, and the software it has updates waiting for.
#[derive(Clone)]
pub(crate) struct Remote(Arc<Mutex<NetState>>, software::Updates);

struct NetState {
    ssid: String,
    band: String,
    /// The last network a join was tried on: the first try at a new one fails (a wrong password, or an open network not
    /// found), so those screens can be seen, and the second works.
    tried: String,
    saved: Vec<Saved>,
}

impl Remote {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(NetState { ssid: WIFI_HOME.into(), band: WIFI_BAND.into(), tried: String::new(), saved: demo_saved() })), software::Updates::default())
    }

    pub(crate) fn updates(&self) -> &software::Updates {
        &self.1
    }

    pub(crate) fn scan(&self) -> Found {
        let net = self.0.lock().unwrap();
        let link = (!net.ssid.is_empty()).then(|| LinkInfo { rssi: Some(WIFI_RSSI), ip: WIFI_IP.into(), mac: WIFI_MAC.into(), dns: WIFI_DNS.into() });
        Found { link, ..demo_found(&net.ssid, &net.saved) }
    }

    pub(crate) fn disconnect(&self) {
        self.0.lock().unwrap().ssid.clear();
    }

    pub(crate) fn forget(&self, id: i64) {
        let mut net = self.0.lock().unwrap();
        if let Some(gone) = net.saved.iter().position(|n| n.id == id).map(|i| net.saved.remove(i)) {
            if net.ssid == gone.ssid {
                net.ssid.clear();
            }
        }
    }

    pub(crate) fn toggle_band(&self) -> String {
        let mut net = self.0.lock().unwrap();
        net.band = if net.band == "a" { "b".into() } else { "a".into() };
        net.band.clone()
    }

    pub(crate) fn join(&self, ssid: &str, open: bool, saved: Option<i64>, later: mpsc::UnboundedSender<Later>) {
        let mut net = self.0.lock().unwrap();
        let in_range = WIFI.iter().any(|(name, ..)| *name == ssid);
        let outcome = if saved.is_some() {
            if in_range { Outcome::Joined } else { Outcome::NotFound }
        } else if net.tried == ssid {
            Outcome::Joined
        } else if open {
            Outcome::NotFound
        } else {
            Outcome::WrongPassword
        };
        net.tried = ssid.to_string();
        if outcome == Outcome::Joined {
            net.ssid = ssid.to_string();
            if saved.is_none() {
                let id = net.saved.iter().map(|n| n.id + 1).max().unwrap_or(0);
                net.saved.push(Saved { id, ssid: ssid.into(), hex: String::new(), secured: !open, state: SavedState::Connected });
            }
        }
        tokio::spawn(async move {
            tokio::time::sleep(JOIN_TIME).await;
            let _ = later.send(Later::Joined(outcome));
        });
    }
}

pub(crate) fn demo_saved() -> Vec<Saved> {
    WIFI_SAVED.iter().map(|(id, ssid, secured)| Saved { id: *id, ssid: (*ssid).into(), hex: String::new(), secured: *secured, state: SavedState::Other }).collect()
}

/// Keys that act as the remote and its drivers would: `c` on and off the charger, `z` asleep and awake, `x` every
/// driver unreachable and back.
pub(crate) fn toggle(key: char, system: &mut System, links_down: &mut bool) {
    match key {
        'c' => system.charging = !system.charging,
        'z' => system.awake = !system.awake,
        'x' => *links_down = !*links_down,
        _ => {}
    }
}

/// The real session over the demo drivers and a made-up remote.
pub(crate) async fn run(weak: &slint::Weak<AppWindow>, actions: &mut mpsc::UnboundedReceiver<UiAction>, front: &mut Frontend) {
    let net = Remote::new();
    let wifi = Wifi::new(net.scan(), WIFI_BAND.into());
    // The sender stays so the link never reports the core gone.
    let (_core_events, events) = mpsc::channel(1);
    if let Err(e) = serve(weak, actions, front, Link::Demo(net), events, System::demo(), wifi).await {
        tracing::error!("demo session failed: {e:#}");
    }
}

#[cfg(test)]
mod placeholder_tests {
    const PLAYBACK: &str = include_str!("../../../../ui/globals/playback.slint");
    const SCREEN: &str = include_str!("../../../../ui/stage/playing-screen.slint");
    const STAND_IN: &str = include_str!("../../../../ui/stage/poster-stand-in.slint");

    // A real remote waiting for a film's artwork must not draw anyone's film: the sample poster is the demo's alone.
    #[test]
    fn no_film_is_drawn_unless_the_demo_asks() {
        for source in [PLAYBACK, SCREEN] {
            assert!(source.contains("<bool> demo-poster;"), "the demo poster has no default, so it is off");
        }
        assert!(!PLAYBACK.contains("title:") && !PLAYBACK.contains("sub:"), "no sample text in the playback's defaults");
        assert!(!STAND_IN.contains("gradient") && !STAND_IN.contains("title"), "the stand-in draws no film");
        assert!(SCREEN.contains("root.poster.width == 0 && root.demo-poster"));
    }
}
