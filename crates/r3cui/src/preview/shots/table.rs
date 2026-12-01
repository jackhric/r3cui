//! The stills: one entry per screen, each putting the model and the window in the state to be photographed.

use super::acts::open_picker;
use super::scene::Scene;
use crate::command::open_keyboard;
use crate::view::screen::Screen;
use crate::NavKey as N;
use crate::{AppWindow, Capture, Control, Fx, InputKind, JoinFail, JoinState, Kb, Onboard, OnboardStep, PageId, Picker, Power, PowerSaving, PowerSetting, Sys, Wifi};
use crate::app::demo::data::{ANDROID_TV, KODI, PLAYSTATION, START_INPUT, WIFI_HOME, XBOX};
use slint::{ComponentHandle, Model as _};
use std::time::Duration;

pub(super) type Step = (&'static str, fn(&AppWindow, &mut Scene));

/// Where the keyboard's key with this label is, in the order `Kb.tap` counts them.
fn index_of(app: &AppWindow, label: &str) -> i32 {
    app.global::<Kb>().get_keys().iter().position(|k| k.label == label).map_or(-1, |i| i as i32)
}

/// D-pad presses that type a plausible password, wandering over the rows.
pub(super) const TYPING: &[N] = &[N::Ok, N::Right, N::Ok, N::Up, N::Ok, N::Left, N::Left, N::Ok, N::Down, N::Down, N::Ok, N::Right, N::Right, N::Ok, N::Up, N::Ok, N::Up, N::Right, N::Ok, N::Ok];

/// The home screen on Kodi with a stream in this audio format, to see its badge.
macro_rules! codec {
    ($name:literal, $format:literal) => {
        ($name, |app, m| {
            app.go_to(PageId::Home, 0);
            m.charging = false;
            m.input = KODI.into();
            m.play();
            m.media_format = $format.into();
        })
    };
}

/// The Connect page's row for a network, by name.
fn row_named(app: &AppWindow, ssid: &str) -> crate::WifiRow {
    app.global::<Wifi>().get_rows().iter().find(|r| r.ssid == ssid).unwrap_or_default()
}

/// How many lines of the connection details come before Disconnect.
fn details_info(m: &Scene) -> i32 {
    crate::view::wifi::details(m.wifi_link.as_ref(), true).1
}

/// A hard key pressed and let go through real key events.
fn tap_key(app: &AppWindow, key: &str) {
    use slint::platform::WindowEvent;
    app.window().dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    app.window().dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

/// The saved network that is out of range.
const OFFICE: &str = "Office";

pub(super) const STEPS: &[Step] = &[
    ("01-receiver", |_, _| {}),
    ("02-inputs", |app, _| app.go_to(PageId::Inputs, app.global::<Control>().get_input_index())),
    ("03-kodi-playing", |app, m| {
        app.go_to(PageId::Home, 0);
        m.input = KODI.into();
    }),
    ("03b-audio", |app, _| open_picker(app, Picker::Audio)),
    ("03c-subtitles", |app, _| open_picker(app, Picker::Subtitles)),
    ("03d-paused", |app, m| {
        app.go_to(PageId::Home, 0);
        m.paused = true;
    }),
    ("04-kodi-browsing", |_, m| {
        m.paused = false;
        m.title.clear();
    }),
    ("05-volume", |app, m| {
        m.play();
        m.volume = 64;
        // Blur Now playing, not the stage it replaces.
        after_swap(app, |app| {
            crate::view::stage::capture(app, Capture::World);
            app.global::<Control>().set_volume_overlay(true);
        });
    }),
    ("06-muted", |_, m| m.muted = true),
    ("07-menu", |app, m| {
        app.global::<Control>().set_volume_overlay(false);
        m.muted = false;
        m.volume = 62;
        app.go_to(PageId::Menu, 1);
    }),
    ("07b-menu-playstation", |_, m| m.input = PLAYSTATION.into()),
    ("07c-menu-xbox", |_, m| m.input = XBOX.into()),
    ("07d-menu-kodi", |_, m| m.input = KODI.into()),
    ("08-menu-hardware", |app, _| app.go_to(PageId::Hardware, 0)),
    ("08b-display", |app, _| app.go_to(PageId::Display, 0)),
    ("08b-display-sleep", |app, _| {
        app.global::<PowerSaving>().set_setting(PowerSetting::Sleep);
        app.go_to(PageId::PowerChoice, app.global::<PowerSaving>().get_sleep().current);
    }),
    ("08c-sound", |app, _| app.go_to(PageId::Sound, 0)),
    ("09-menu-power", |app, _| {
        app.go_to(PageId::Menu, 0);
        app.global::<Power>().invoke_open();
    }),
    ("10-playstation", |app, m| {
        app.go_to(PageId::Home, 0);
        m.input = START_INPUT.into();
    }),
    ("11-xbox", |_, m| m.input = XBOX.into()),
    ("12-android-tv", |_, m| m.input = ANDROID_TV.into()),
    ("13-receiver-off", |_, m| {
        m.input = KODI.into();
        m.power_on = false;
    }),
    ("14-wifi", |app, m| {
        m.power_on = true;
        app.go_to(PageId::Wifi, 0);
    }),
    ("14b-wifi-not-connected", |app, m| {
        m.wifi_ssid.clear();
        m.wifi_link = None;
        m.wifi_saved.iter_mut().for_each(|n| n.connected = false);
        app.go_to(PageId::Wifi, 1);
    }),
    ("14c-wifi-details", |app, m| {
        let home = Scene::new();
        (m.wifi_ssid, m.wifi_saved, m.wifi_link) = (home.wifi_ssid.clone(), home.wifi_saved.clone(), home.wifi_link.clone());
        app.go_to(PageId::WifiDetails, details_info(m));
    }),
    ("14c2-wifi-details-forget", |app, m| app.go_to(PageId::WifiDetails, details_info(m) + 1)),
    ("14c3-wifi-forget", |app, m| {
        app.global::<Wifi>().set_forget_name(m.wifi_ssid.as_str().into());
        app.go_to(PageId::WifiForget, 0);
    }),
    ("14d-wifi-connect", |app, _| app.go_to(PageId::WifiConnect, 0)),
    ("14d2-wifi-saved-network", |app, _| {
        app.global::<Wifi>().set_target(row_named(app, OFFICE));
        app.go_to(PageId::WifiNetwork, 0);
    }),
    ("14e-wifi-scanning", |app, m| {
        m.scanning = true;
        app.go_to(PageId::WifiConnect, 0);
    }),
    ("14f-wifi-idle", |_, m| m.scanning = false),
    ("15-keyboard", |app, _| {
        app.global::<Wifi>().set_target(row_named(app, "Neighbour-5G"));
        app.global::<Kb>().invoke_reset();
        app.go_to(PageId::Keyboard, 0);
        for k in TYPING {
            app.global::<Kb>().invoke_nav(*k);
        }
    }),
    ("15a-keyboard-symbols", |app, _| app.global::<Kb>().invoke_tap(index_of(app, "123"))),
    ("15b-keyboard-url", |app, _| open_keyboard(app, InputKind::Url)),
    ("15c-keyboard-email", |app, _| open_keyboard(app, InputKind::Email)),
    ("15d-keyboard-text", |app, _| open_keyboard(app, InputKind::Text)),
    ("16-joining", |app, _| {
        open_keyboard(app, InputKind::Password);
        app.global::<Wifi>().set_join_state(JoinState::Joining);
    }),
    ("16b-password-typed", |app, _| {
        open_keyboard(app, InputKind::Password);
        for k in TYPING {
            app.global::<Kb>().invoke_nav(*k);
        }
        app.global::<Wifi>().set_join_state(JoinState::Idle);
    }),
    ("17-wrong-password", |app, _| {
        app.global::<Wifi>().set_wrong_password(true);
        app.global::<Kb>().invoke_resume();
    }),
    ("17b-join-not-found", |app, _| {
        app.global::<Wifi>().set_wrong_password(false);
        app.global::<Wifi>().set_target(row_named(app, "Guest"));
        app.global::<Wifi>().set_failure(JoinFail::NotFound);
        app.go_to(PageId::JoinFailed, 0);
    }),
    ("17c-join-timed-out", |app, _| {
        app.global::<Wifi>().set_target(row_named(app, WIFI_HOME));
        app.global::<Wifi>().set_failure(JoinFail::TimedOut);
    }),
    ("19-ha-down", |app, m| {
        app.global::<Wifi>().set_join_state(JoinState::Idle);
        m.links_down = true;
    }),
    ("20-home-warning", |app, _| app.go_to(PageId::Home, 0)),
    // Global control's keys while the integration behind them is unreachable: each says so instead of acting.
    ("20b-volume-unreachable", |app, _| app.global::<Control>().set_volume_overlay(true)),
    ("20c-power-unreachable", |app, _| {
        app.global::<Control>().set_volume_overlay(false);
        tap_key(app, crate::input::keys::POWER);
    }),
    ("20d-voice-unreachable", |app, _| tap_key(app, crate::input::keys::INPUT)),
    ("21-charging", |_, m| {
        m.links_down = false;
        m.charging = true;
    }),
    ("22-charging-home", |app, _| app.global::<Sys>().set_charge_card(false)),
    ("23-charging-kodi", |_, m| {
        m.input = KODI.into();
        m.play();
    }),
    codec!("30-codec-00", "TrueHD Atmos 7.1"),
    codec!("30-codec-01", "DD+ Atmos 5.1"),
    codec!("30-codec-02", "DTS:X 7.1"),
    codec!("30-codec-03", "DTS-HD MA 7.1"),
    codec!("30-codec-04", "DTS-HD HRA 5.1"),
    codec!("30-codec-05", "DTS 5.1"),
    codec!("30-codec-06", "TrueHD 7.1"),
    codec!("30-codec-07", "DD+ 5.1"),
    codec!("30-codec-08", "Dolby Digital 5.1"),
    codec!("30-codec-09", "FLAC 2.0"),
    codec!("30-codec-10", "Alac 2 channels"),
    codec!("30-codec-11", "Opus 5.1"),
    codec!("30-codec-12", "MP3 stereo"),
    codec!("30-codec-13", "AAC-LC stereo"),
    codec!("30-codec-14", "Pcm_S24Le 2 channels"),
    ("40-onboarding-welcome", |app, _| {
        app.global::<Sys>().set_charge_card(false);
        app.global::<Onboard>().invoke_begin();
    }),
    ("41-onboarding-integrations", |app, _| app.global::<Onboard>().invoke_go_step(OnboardStep::Integrations, true)),
    ("42-onboarding-global-control", |app, _| app.global::<Onboard>().invoke_go_step(OnboardStep::GlobalControl, true)),
    ("43-onboarding-keys", |app, _| app.global::<Onboard>().invoke_go_step(OnboardStep::Keys, true)),
    ("44-onboarding-setup", |app, _| app.global::<Onboard>().invoke_go_step(OnboardStep::Setup, true)),
    ("45-onboarding-left", |app, _| {
        app.global::<Onboard>().invoke_leave(false);
        app.go_to(PageId::Home, 0);
    }),
];

/// Run `f` once the stage swap under way has finished.
pub(super) fn after_swap(app: &AppWindow, f: impl FnOnce(&AppWindow) + 'static) {
    let weak = app.as_weak();
    slint::Timer::single_shot(Duration::from_millis(300), move || {
        let Some(app) = weak.upgrade() else { return };
        if app.global::<Fx>().get_swapping() {
            after_swap(&app, f);
        } else {
            f(&app);
        }
    });
}
