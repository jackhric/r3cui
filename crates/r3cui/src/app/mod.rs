//! The app's state and its loop: what the UI asks for (`UiAction`), what background work reports back (`Later`),
//! the model the screen shows, and the session that joins the core and the drivers to it.

pub(crate) mod boot;
#[cfg(feature = "demo")]
pub(crate) mod demo;
pub(crate) mod flags;
pub(crate) mod global;
pub(crate) mod integrations;
pub(crate) mod keypad;
pub(crate) mod legacy;
pub(crate) mod meter;
pub(crate) mod model;
pub(crate) mod onboarding;
pub(crate) mod optimistic;
pub(crate) mod prefs;
pub(crate) mod registry;
pub(crate) mod reset;
pub(crate) mod sample;
pub(crate) mod session;
pub(crate) mod settings;
pub(crate) mod software;
pub(crate) mod swatch;
pub(crate) mod voice;
pub(crate) mod webconfig;

use crate::hardware::backlight;
use crate::input::{slider, Button};
use crate::{Picker, PowerAction};
use crate::remote::wifi;

pub(crate) enum UiAction {
    /// A remote button (on the desktop, a key standing in for one).
    Button(Button),
    /// A key with an action was held long enough: run it.
    Hold(Button),
    /// The play button on Now Playing: for the input's UI slot.
    PlayPause,
    /// Desktop only: a key that toggles part of the demo (see `demo::toggle`).
    #[cfg_attr(not(feature = "demo"), allow(dead_code))]
    DemoKey(char),
    SelectInput(String),
    Power(PowerAction),
    PowerHeld,
    WifiScan,
    WifiRefresh,
    WifiBand,
    WifiJoin { ssid: String, hex: String, password: String, saved: Option<i64> },
    /// Take the remote off Wi-Fi until a network is joined.
    WifiDisconnect,
    /// Remove a saved network.
    WifiForget(i64),
    /// Join the network of the last attempt again, with the same password.
    WifiRetry,
    /// Give up the join in progress.
    WifiCancel,
    Backlight(backlight::Light),
    Seek(i32),
    OpenPicker(Picker),
    /// A row of the picker, by position.
    PickTrack(Picker, usize),
    Slider(slider::Gesture),
    /// Settings → Integrations.
    Integrations(Settings),
    Display { brightness: i32, auto: bool },
    /// Wake the remote as a key press would, for input that does not come through the keys (remote control).
    Wake,
    /// The voice key, down or up, while something takes voice.
    VoiceKey { down: bool },
    VoiceDismiss,
    Software(software::Action),
    /// A row of the Language page: the language to speak, by its place in `i18n::LANGUAGES`.
    Language(usize),
    /// A row of a power-saving picker: its place in that setting's list.
    PowerSaving(crate::PowerSetting, usize),
    /// Hardware → Time.
    Clock(crate::clock::Action),
    /// r3cui's data has been wiped: start over from what is left.
    Reset,
    /// A browser's request to the web configurator, answered on `reply`.
    Web(webconfig::Call, tokio::sync::oneshot::Sender<webconfig::Answer>),
}
#[derive(Debug)]
pub(crate) enum Settings {
    Open,
    /// From the empty Inputs page: where its inputs get set up or its source mended.
    OpenForInputs,
    Pick(usize),
    Back,
    /// The keyboard's Done.
    Text(String),
    /// The d-pad on the keypad, with the photo's key boxes.
    Step(crate::NavKey, Vec<keypad::Place>),
    /// A key pressed on the keypad that is not for moving.
    Jump(crate::PhysicalKey, Vec<keypad::Place>),
    /// A touch on a key of the keypad.
    Tap(crate::PhysicalKey),
    /// The hold on Reset global control was kept.
    Reset,
}

/// Results of work that finishes later than the request that started it.
pub(crate) enum Later {
    Wifi(wifi::Found),
    /// A join has ended.
    Joined(wifi::Outcome),
    /// The core's Wi-Fi status, asked for after it said it connected.
    JoinStatus(serde_json::Value),
    /// The slider's throttled volume command is due.
    SendVolume,
    /// What an Integrations picker offers, as its driver answered.
    Targets { driver: String, kind: r3cui_sdk::api::TargetKind, targets: Vec<r3cui_sdk::api::Target> },
    /// The device answered a pairing's start: it shows its code, or it did not.
    PairStarted(Result<Box<dyn r3cui_sdk::api::Pairer>, r3cui_sdk::api::PairError>),
    /// The pairing's verdict on a code, with the pairing handed back for another try.
    PairChecked(Result<r3cui_sdk::api::Paired, r3cui_sdk::api::PairError>, Box<dyn r3cui_sdk::api::Pairer>),
    /// What the System pages asked the remote or the net for.
    Software(software::Event),
    /// The bridge did not end a session's audio in time after the key was let go.
    VoiceEndDue(u32),
    /// The voice key has been held long enough for the core to record.
    VoiceStartDue(u32),
    /// The remote's language, zone and clock.
    Localization(crate::coreapi::LocalizationCfg),
    /// The zones the core takes.
    TimeZones(Vec<String>),
    /// A time server's answer: how far behind it the system clock is, in ms.
    TimeSynced { server: String, answer: Result<i64, String> },
    /// The power-saving settings the core took.
    PowerSaving(crate::coreapi::PowerSavingCfg),
}
