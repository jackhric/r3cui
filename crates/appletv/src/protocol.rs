//! The Companion Link vocabulary: frame types, message keys and names, and the command codes. All of it as pyatv's
//! `protocols/companion` has it (`connection.py`, `protocol.py`, `api.py`).

use crate::opack::Value;

pub mod frame {
    pub const PAIR_SETUP_START: u8 = 3;
    pub const PAIR_SETUP_NEXT: u8 = 4;
    pub const PAIR_VERIFY_START: u8 = 5;
    pub const PAIR_VERIFY_NEXT: u8 = 6;
    pub const UNENCRYPTED_OPACK: u8 = 7;
    pub const ENCRYPTED_OPACK: u8 = 8;
    pub const PLAIN_OPACK: u8 = 9;
}

pub mod key {
    pub const NAME: &str = "_i";
    pub const KIND: &str = "_t";
    pub const XID: &str = "_x";
    pub const CONTENT: &str = "_c";
    pub const ERROR_MESSAGE: &str = "_em";
    pub const PAIRING_DATA: &str = "_pd";
    pub const PASSWORD_TYPE: &str = "_pwTy";
    pub const AUTH_TYPE: &str = "_auTy";
    pub const SERVICE_TYPE: &str = "_srvT";
    pub const SESSION_ID: &str = "_sid";
    pub const PROTOCOL_VERSION: &str = "ProtocolVersionKey";
    pub const REGISTER_EVENTS: &str = "_regEvents";
    pub const HID_COMMAND: &str = "_hidC";
    pub const BUTTON_STATE: &str = "_hBtS";
    pub const MEDIA_COMMAND: &str = "_mcc";
    pub const BUNDLE_ID: &str = "_bundleID";
    pub const URL: &str = "_urlS";
    pub const STATE: &str = "state";
    pub const SKIP_SECONDS: &str = "_skpS";
    pub const NOW_PLAYING_INFO: &str = "NowPlayingInfoKey";
}

pub mod kind {
    pub const EVENT: u64 = 1;
    pub const REQUEST: u64 = 2;
    pub const RESPONSE: u64 = 3;
}

pub mod name {
    pub const SYSTEM_INFO: &str = "_systemInfo";
    pub const SESSION_START: &str = "_sessionStart";
    pub const TV_REMOTE_SESSION_START: &str = "TVRCSessionStart";
    pub const INTEREST: &str = "_interest";
    pub const HID: &str = "_hidC";
    pub const MEDIA: &str = "_mcc";
    pub const LAUNCH_APP: &str = "_launchApp";
    pub const FETCH_APPS: &str = "FetchLaunchableApplicationsEvent";
    pub const FETCH_ATTENTION: &str = "FetchAttentionState";
    pub const SYSTEM_STATUS: &str = "SystemStatus";
    pub const TV_SYSTEM_STATUS: &str = "TVSystemStatus";
    pub const NOW_PLAYING: &str = "NowPlayingInfo";
    pub const FETCH_NOW_PLAYING: &str = "FetchCurrentNowPlayingInfoEvent";
}

pub const TV_REMOTE_SERVICE: &str = "com.apple.tvremoteservices";
pub const TV_REMOTE_PROTOCOL: &str = "1.2";
pub const PASSWORD_TYPE_PIN: u64 = 1;
pub const AUTH_TYPE_HOMEKIT: u64 = 4;

pub mod button {
    pub const DOWN: u64 = 1;
    pub const UP: u64 = 2;
}

macro_rules! codes {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $code:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant = $code),+
        }

        impl $name {
            pub fn code(self) -> u64 {
                self as u64
            }

            pub fn from_code(code: u64) -> Option<Self> {
                match code {
                    $($code => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

codes! {
    /// A button of the remote, sent as a press and a release.
    HidCommand {
        Up = 1,
        Down = 2,
        Left = 3,
        Right = 4,
        Menu = 5,
        Select = 6,
        Home = 7,
        VolumeUp = 8,
        VolumeDown = 9,
        Siri = 10,
        Screensaver = 11,
        Sleep = 12,
        Wake = 13,
        PlayPause = 14,
        ChannelUp = 15,
        ChannelDown = 16,
        Guide = 17,
        PageUp = 18,
        PageDown = 19,
    }
}

codes! {
    MediaCommand {
        Play = 1,
        Pause = 2,
        NextTrack = 3,
        PreviousTrack = 4,
        SkipBy = 7,
    }
}

codes! {
    /// What the TV calls its attention state: how awake it is.
    Attention {
        Asleep = 1,
        Screensaver = 2,
        Awake = 3,
        Idle = 4,
    }
}

impl Attention {
    pub fn is_on(self) -> bool {
        self != Attention::Asleep
    }
}

pub fn request(name: &str, content: Value, xid: u64) -> Value {
    message(name, kind::REQUEST, content, xid)
}

pub fn event(name: &str, content: Value, xid: u64) -> Value {
    message(name, kind::EVENT, content, xid)
}

pub fn response(to: &Value, content: Value) -> Value {
    message(to.get(key::NAME).and_then(Value::as_str).unwrap_or_default(), kind::RESPONSE, content, to.get(key::XID).and_then(Value::as_u64).unwrap_or_default())
}

/// The answer to a request the TV has no handler for, or will not carry out.
pub fn failure(to: &Value, error: &str) -> Value {
    let mut refused = response(to, Value::Dict(Vec::new()));
    if let Value::Dict(pairs) = &mut refused {
        pairs.push((Value::from(key::ERROR_MESSAGE), Value::from(error)));
    }
    refused
}

fn message(name: &str, kind: u64, content: Value, xid: u64) -> Value {
    Value::dict([(key::NAME, Value::from(name)), (key::KIND, Value::Int(kind)), (key::CONTENT, content), (key::XID, Value::Int(xid))])
}
