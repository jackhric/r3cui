//! What answers for the remote itself: the core, or in the demo a made-up remote with a Wi-Fi to join.

use crate::app::software::Access;
use crate::app::Later;
use crate::hardware::backlight::Backlight;
use crate::remote::selfupdate::Release;
use crate::remote::software::{self, Progress};
use crate::remote::system;
use crate::remote::voice;
use crate::remote::voicesetup;
use crate::remote::wifi::{self, Attempt, Found, Request, Wifi};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

#[cfg(feature = "demo")]
const DEMO_LANGUAGE_ENV: &str = "R3CUI_LANGUAGE";

#[derive(Clone)]
pub(crate) enum Link {
    Core(crate::coreapi::Core),
    #[cfg(feature = "demo")]
    Demo(crate::app::demo::Remote),
}

impl Link {
    pub(crate) fn backlight(&self) -> Option<Backlight> {
        match self {
            Self::Core(core) => Some(Backlight::start(core.clone())),
            #[cfg(feature = "demo")]
            Self::Demo(_) => None,
        }
    }

    /// How long to wait before looking again at the Wi-Fi: the core's `wait`, or less in the demo.
    pub(crate) fn settle(&self, wait: Duration) -> Duration {
        match self {
            Self::Core(_) => wait,
            #[cfg(feature = "demo")]
            Self::Demo(_) => wait.min(crate::app::demo::WIFI_SETTLE),
        }
    }

    /// The network the remote is on, and what it can see.
    pub(crate) async fn scan(&self) -> Found {
        match self {
            Self::Core(core) => wifi::scan(core).await,
            #[cfg(feature = "demo")]
            Self::Demo(net) => net.scan(),
        }
    }

    pub(crate) fn start_scan(&self, wifi: &mut Wifi) {
        match self {
            Self::Core(core) => wifi.start_scan(core),
            #[cfg(feature = "demo")]
            Self::Demo(_) => wifi.scanning = true,
        }
    }

    pub(crate) async fn toggle_band(&self, wifi: &mut Wifi) {
        match self {
            Self::Core(core) => wifi.toggle_band(core).await,
            #[cfg(feature = "demo")]
            Self::Demo(net) => wifi.band = net.toggle_band(),
        }
    }

    /// Whether the join started; if not, the caller reports the failure itself. The demo answers through `later`.
    #[cfg_attr(not(feature = "demo"), allow(unused_variables))]
    pub(crate) async fn join(&self, wifi: &mut Wifi, request: Request, later: &UnboundedSender<Later>) -> bool {
        match self {
            Self::Core(core) => wifi.join(core, request).await,
            #[cfg(feature = "demo")]
            Self::Demo(net) => {
                net.join(&request.ssid, request.password.is_empty(), request.saved, later.clone());
                wifi.begin_join(request);
                true
            }
        }
    }

    /// The core's Wi-Fi status, to see which network the remote is on.
    pub(crate) async fn wifi_status(&self) -> Option<serde_json::Value> {
        match self {
            Self::Core(core) => core.fetch(crate::coreapi::messages::GET_WIFI_STATUS).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => None,
        }
    }

    /// Take the remote off Wi-Fi until a network is joined.
    pub(crate) fn disconnect(&self) {
        match self {
            Self::Core(core) => wifi::disconnect(core),
            #[cfg(feature = "demo")]
            Self::Demo(net) => net.disconnect(),
        }
    }

    /// Remove a saved network.
    pub(crate) fn forget_saved(&self, id: i64) {
        match self {
            Self::Core(core) => wifi::forget(core, id),
            #[cfg(feature = "demo")]
            Self::Demo(net) => net.forget(id),
        }
    }

    /// A join that did not end on its network: take away the network it saved.
    pub(crate) fn forget(&self, attempt: &Attempt) {
        if let (Self::Core(core), Some(id)) = (self, attempt.to_forget()) {
            wifi::forget(core, id);
        }
    }

    pub(crate) fn set_display(&self, brightness: i32, auto: bool) {
        match self {
            Self::Core(core) => system::set_display(core, brightness, auto),
            #[cfg(feature = "demo")]
            Self::Demo(_) => {}
        }
    }

    pub(crate) async fn firmware_info(&self, force: bool) -> Result<crate::coreapi::SystemUpdateInfo, String> {
        match self {
            Self::Core(core) => software::firmware_info(core, force).await,
            #[cfg(feature = "demo")]
            Self::Demo(remote) => Ok(remote.updates().firmware_info()),
        }
    }

    #[cfg_attr(not(feature = "demo"), allow(unused_variables))]
    pub(crate) async fn start_firmware(&self, id: &str, later: &UnboundedSender<Later>) -> Result<crate::coreapi::UpdateStart, crate::coreapi::UpdateRefusal> {
        match self {
            Self::Core(core) => software::start_firmware(core, id).await,
            #[cfg(feature = "demo")]
            Self::Demo(remote) => remote.updates().start_firmware(later),
        }
    }

    pub(crate) async fn web_enabled(&self) -> Result<bool, String> {
        match self {
            Self::Core(core) => software::web_enabled(core).await,
            #[cfg(feature = "demo")]
            Self::Demo(remote) => Ok(remote.updates().web_enabled()),
        }
    }

    /// Turns the web configurator on with this PIN, or off.
    pub(crate) async fn set_web(&self, pin: Option<&str>) -> Result<(), String> {
        match self {
            Self::Core(core) => software::set_web(core, pin).await,
            #[cfg(feature = "demo")]
            Self::Demo(remote) => {
                remote.updates().set_web(pin.is_some());
                Ok(())
            }
        }
    }

    pub(crate) async fn address(&self) -> String {
        match self {
            Self::Core(core) => software::address(core).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => crate::app::demo::data::REMOTE_ADDRESS.into(),
        }
    }

    /// The newest r3cui release, if it is newer than the one running.
    pub(crate) async fn latest_release(&self) -> Result<Option<Release>, String> {
        match self {
            Self::Core(_) => software::latest_release().await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(Some(crate::app::demo::software::release())),
        }
    }

    pub(crate) async fn install_r3(&self, release: Release, access: Access, progress: Progress) -> Result<(), String> {
        match self {
            Self::Core(core) => software::install_r3(core, release, access, progress).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => crate::app::demo::software::install_r3(progress).await,
        }
    }

    pub(crate) async fn uninstall(&self, access: Access) -> Result<(), String> {
        match self {
            Self::Core(core) => software::uninstall(core, access).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => crate::app::demo::software::uninstall().await,
        }
    }

    /// Whether r3cui's voice integration is the remote's voice assistant, with the microphone on.
    pub(crate) async fn voice_ready(&self) -> Result<bool, String> {
        match self {
            Self::Core(core) => voicesetup::state(core).await.map(|s| s == voicesetup::State::Ready),
            #[cfg(feature = "demo")]
            Self::Demo(remote) => Ok(remote.updates().voice_ready()),
        }
    }

    /// The remote's language, zone and clock, which r3cui follows. The demo speaks English, or `R3CUI_LANGUAGE`
    /// (`de_DE`), so the tour can be taken in each language, and keeps this machine's zone.
    pub(crate) async fn localization(&self) -> Result<crate::coreapi::LocalizationCfg, String> {
        match self {
            Self::Core(core) => core.call(&crate::coreapi::GetLocalizationCfg {}).await.map_err(|e| e.to_string()),
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(crate::coreapi::LocalizationCfg {
                language_code: std::env::var(DEMO_LANGUAGE_ENV).unwrap_or_else(|_| crate::i18n::LANGUAGES[0].code.to_string()),
                ..Default::default()
            }),
        }
    }

    /// The zones the core takes; the demo takes every one r3cui knows.
    pub(crate) async fn time_zones(&self) -> Result<Vec<String>, String> {
        match self {
            Self::Core(core) => core.call(&crate::coreapi::GetTimezoneNames {}).await.map_err(|e| e.to_string()),
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(crate::clock::zones::builtin()),
        }
    }

    pub(crate) async fn set_time_zone(&self, name: String) -> Result<(), String> {
        match self {
            Self::Core(core) => core.call(&crate::coreapi::SetTimeZone { time_zone: name }).await.map(drop).map_err(|e| e.to_string()),
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(()),
        }
    }

    pub(crate) async fn set_time_format(&self, h24: bool) -> Result<(), String> {
        match self {
            Self::Core(core) => core.call(&crate::coreapi::SetTimeFormat { time_format_24h: h24 }).await.map(drop).map_err(|e| e.to_string()),
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(()),
        }
    }

    /// How far the system clock is behind `server`'s, in ms. The demo's clock is right, and asks no one.
    pub(crate) async fn time_offset(&self, server: &str) -> Result<i64, String> {
        match self {
            Self::Core(_) => crate::clock::ntp::offset_ms(server).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(0),
        }
    }

    /// Sends the remote's power-saving settings, whole; the core answers with what it now has.
    pub(crate) async fn set_power_saving(&self, cfg: crate::coreapi::PowerSavingCfg) -> Result<crate::coreapi::PowerSavingCfg, String> {
        match self {
            Self::Core(core) => core.call(&cfg).await.map_err(|e| e.to_string()),
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(cfg),
        }
    }

    /// Makes `code` the remote's language too, so its other screens agree with r3cui.
    pub(crate) async fn set_language(&self, code: &str) -> Result<(), String> {
        match self {
            Self::Core(core) => core.call(&crate::coreapi::SetLanguage { language_code: code.to_string() }).await.map(drop).map_err(|e| e.to_string()),
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(()),
        }
    }

    /// Whether the r3cui bridge on the remote is not the one this r3cui carries.
    pub(crate) async fn bridge_outdated(&self) -> Result<bool, String> {
        match self {
            Self::Core(core) => voicesetup::outdated(core).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(false),
        }
    }

    pub(crate) async fn update_bridge(&self, access: Access) -> Result<(), String> {
        match self {
            Self::Core(core) => voicesetup::update(core, access).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => Ok(()),
        }
    }

    /// Uploads the logs; returns the paste's link. The demo has none to share and says so.
    pub(crate) async fn share_logs(&self, access: Access, core_log: bool) -> Result<String, String> {
        match self {
            Self::Core(core) => crate::remote::logshare::share(core, access, core_log).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => Err("The demo has no logs to share.".into()),
        }
    }

    pub(crate) async fn install_voice(&self, access: Access) -> Result<(), String> {
        match self {
            Self::Core(core) => voicesetup::install(core, access).await,
            #[cfg(feature = "demo")]
            Self::Demo(remote) => crate::app::demo::software::install_voice(remote.updates()).await,
        }
    }

    /// r3cui's bridge, which brings the remote's recorded audio; the demo has no microphone.
    pub(crate) fn bridge(&self) -> Option<r3cui_bridge::link::Link> {
        match self {
            Self::Core(_) => Some(r3cui_bridge::link::connect_loop()),
            #[cfg(feature = "demo")]
            Self::Demo(_) => None,
        }
    }

    /// How long the bridge gets to end a session's audio after the key is let go: none without one.
    pub(crate) fn voice_grace(&self) -> Duration {
        match self {
            Self::Core(_) => crate::app::voice::END_GRACE,
            #[cfg(feature = "demo")]
            Self::Demo(_) => Duration::ZERO,
        }
    }

    pub(crate) async fn voice_start(&self, session: u32) {
        match self {
            Self::Core(core) => voice::start(core, session).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => crate::app::demo::voice::talk(session),
        }
    }

    pub(crate) async fn voice_end(&self, session: u32) {
        match self {
            Self::Core(core) => voice::end(core, session).await,
            #[cfg(feature = "demo")]
            Self::Demo(_) => crate::app::demo::voice::stop(session),
        }
    }

    /// Out of standby, as a key press does: the core only hears real keys.
    pub(crate) fn wake(&self) {
        match self {
            Self::Core(core) => {
                let core = core.clone();
                tokio::spawn(async move {
                    if let Err(e) = core.set_power_mode(crate::coreapi::PowerMode::Normal).await {
                        tracing::warn!("waking the remote: {e}");
                    }
                });
            }
            #[cfg(feature = "demo")]
            Self::Demo(_) => {}
        }
    }

    /// Reboots or switches off the remote. The demo has nothing to switch off, so it only says so.
    pub(crate) fn system_command(&self, command: crate::coreapi::SystemCommand) {
        match self {
            Self::Core(core) => {
                let core = core.clone();
                tokio::spawn(async move {
                    if let Err(e) = core.system_command(command).await {
                        tracing::warn!("{command:?}: {e}");
                    }
                });
            }
            #[cfg(feature = "demo")]
            Self::Demo(_) => tracing::info!("{command:?} (demo: nothing switched off)"),
        }
    }
}
