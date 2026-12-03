//! The remote's hard keys: what each is called, the text each arrives as, and where a tap on one goes.
use r3cui_sdk::api::RemoteKey;
use slint::platform::Key;
use slint::SharedString;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Button {
    Back,
    Home,
    Menu,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    #[serde(rename = "ok")]
    DpadMiddle,
    VolumeUp,
    VolumeDown,
    Mute,
    ChannelUp,
    ChannelDown,
    Prev,
    Play,
    Next,
    Stop,
    Record,
    /// The Remote Two's colour keys. Blue is its Menu.
    Red,
    Green,
    Yellow,
}

/// Where a button goes: the global volume, or the current input's remote slot. Power and the input key are r3cui's
/// own and handled in the window, as is Home but for a tap on the home screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Volume(VolumeKey),
    Remote(RemoteKey),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeKey {
    Up,
    Down,
    Mute,
}

/// The text each hard key arrives as: from evdev on the device, from the keyboard on the desktop, from scripts in
/// the previews. The window gets the same values as `KeyChars`.
pub mod keys {
    pub const HOME: &str = "h";
    pub const MENU: &str = "m";
    pub const INPUT: &str = "v";
    pub const POWER: &str = "p";
    pub const VOLUME_UP: &str = "+";
    pub const VOLUME_DOWN: &str = "-";
    pub const MUTE: &str = "0";
    pub const PLAY: &str = " ";
    pub const PREV: &str = ",";
    pub const NEXT: &str = ".";
    pub const STOP: &str = "s";
    pub const RECORD: &str = "r";
    pub const RED: &str = "1";
    pub const GREEN: &str = "2";
    pub const YELLOW: &str = "3";
}

impl Button {
    /// Desktop stand-in for the hard keys: arrows/Enter = d-pad, Backspace/Esc = back, H = home,
    /// M = menu, +/- = volume, 0 = mute, PgUp/PgDn = channel, Space = play, `,` `.` = prev/next,
    /// S = stop, R = record, 1 2 3 = red, green, yellow. The power key (P) is handled in the UI, which times the hold.
    pub fn from_key(text: &str) -> Option<Self> {
        let c = text.chars().next()?;
        let is = |k: Key| c == char::from(k);
        let lower = text[..c.len_utf8()].to_ascii_lowercase();
        Some(match lower.as_str() {
            _ if is(Key::UpArrow) => Self::DpadUp,
            _ if is(Key::DownArrow) => Self::DpadDown,
            _ if is(Key::LeftArrow) => Self::DpadLeft,
            _ if is(Key::RightArrow) => Self::DpadRight,
            _ if is(Key::Return) => Self::DpadMiddle,
            _ if is(Key::Backspace) || is(Key::Escape) => Self::Back,
            _ if is(Key::PageUp) => Self::ChannelUp,
            _ if is(Key::PageDown) => Self::ChannelDown,
            keys::HOME => Self::Home,
            keys::MENU => Self::Menu,
            keys::VOLUME_UP | "=" => Self::VolumeUp,
            keys::VOLUME_DOWN => Self::VolumeDown,
            keys::MUTE => Self::Mute,
            keys::PLAY => Self::Play,
            keys::PREV => Self::Prev,
            keys::NEXT => Self::Next,
            keys::STOP => Self::Stop,
            keys::RECORD => Self::Record,
            keys::RED => Self::Red,
            keys::GREEN => Self::Green,
            keys::YELLOW => Self::Yellow,
            _ => return None,
        })
    }

    /// The inverse of [`Button::from_key`].
    pub fn key_text(self) -> SharedString {
        let key = |k: Key| SharedString::from(char::from(k).to_string());
        match self {
            Self::DpadUp => key(Key::UpArrow),
            Self::DpadDown => key(Key::DownArrow),
            Self::DpadLeft => key(Key::LeftArrow),
            Self::DpadRight => key(Key::RightArrow),
            Self::DpadMiddle => key(Key::Return),
            Self::Back => key(Key::Backspace),
            Self::ChannelUp => key(Key::PageUp),
            Self::ChannelDown => key(Key::PageDown),
            Self::Home => keys::HOME.into(),
            Self::Menu => keys::MENU.into(),
            Self::VolumeUp => keys::VOLUME_UP.into(),
            Self::VolumeDown => keys::VOLUME_DOWN.into(),
            Self::Mute => keys::MUTE.into(),
            Self::Play => keys::PLAY.into(),
            Self::Prev => keys::PREV.into(),
            Self::Next => keys::NEXT.into(),
            Self::Stop => keys::STOP.into(),
            Self::Record => keys::RECORD.into(),
            Self::Red => keys::RED.into(),
            Self::Green => keys::GREEN.into(),
            Self::Yellow => keys::YELLOW.into(),
        }
    }

    /// Whether the user can give this key a held action. The one place that says which keys are locked: Home, Power,
    /// Voice, Menu, volume and the d-pad's arrows are the remote's own.
    pub fn takes_action(self) -> bool {
        match self {
            Self::Back | Self::DpadMiddle | Self::ChannelUp | Self::ChannelDown | Self::Record | Self::Stop | Self::Prev | Self::Play | Self::Next | Self::Red | Self::Green | Self::Yellow => true,
            Self::Home | Self::Menu | Self::DpadUp | Self::DpadDown | Self::DpadLeft | Self::DpadRight | Self::VolumeUp | Self::VolumeDown | Self::Mute => false,
        }
    }

    /// `None` for a key a tap does nothing for.
    pub fn route(self) -> Option<Route> {
        use {RemoteKey as K, Route::*};
        Some(match self {
            Self::VolumeUp => Volume(VolumeKey::Up),
            Self::VolumeDown => Volume(VolumeKey::Down),
            Self::Mute => Volume(VolumeKey::Mute),
            Self::Home => Remote(K::Home),
            Self::Back => Remote(K::Back),
            Self::Menu => Remote(K::Menu),
            Self::DpadUp => Remote(K::Up),
            Self::DpadDown => Remote(K::Down),
            Self::DpadLeft => Remote(K::Left),
            Self::DpadRight => Remote(K::Right),
            Self::DpadMiddle => Remote(K::Select),
            Self::ChannelUp => Remote(K::ChannelUp),
            Self::ChannelDown => Remote(K::ChannelDown),
            Self::Prev => Remote(K::Previous),
            Self::Play => Remote(K::PlayPause),
            Self::Next => Remote(K::Next),
            Self::Stop => Remote(K::Stop),
            Self::Record => Remote(K::Record),
            Self::Red | Self::Green | Self::Yellow => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_text_is_the_inverse_of_from_key() {
        use Button::*;
        for b in [Back, Home, Menu, DpadUp, DpadDown, DpadLeft, DpadRight, DpadMiddle, VolumeUp, VolumeDown, Mute, ChannelUp, ChannelDown, Prev, Play, Next, Stop, Record, Red, Green, Yellow] {
            assert_eq!(Button::from_key(&b.key_text()), Some(b));
        }
        assert_eq!(Button::from_key("H"), Some(Home));
    }

    #[test]
    fn home_reaches_the_inputs_remote_slot() {
        assert_eq!(Button::Home.route(), Some(Route::Remote(RemoteKey::Home)));
    }

    #[test]
    fn only_the_keys_a_user_may_take_hold_an_action() {
        use Button::*;
        let all = [Back, Home, Menu, DpadUp, DpadDown, DpadLeft, DpadRight, DpadMiddle, VolumeUp, VolumeDown, Mute, ChannelUp, ChannelDown, Prev, Play, Next, Stop, Record, Red, Green, Yellow];
        let open: Vec<Button> = all.into_iter().filter(|b| b.takes_action()).collect();
        assert_eq!(open, [Back, DpadMiddle, ChannelUp, ChannelDown, Prev, Play, Next, Stop, Record, Red, Green, Yellow]);
    }

    #[test]
    fn buttons_are_kept_in_kebab_case_and_ok_is_ok() {
        let name = |b: Button| serde_json::to_string(&b).unwrap();
        assert_eq!(name(Button::DpadMiddle), "\"ok\"");
        assert_eq!(name(Button::ChannelUp), "\"channel-up\"");
        assert_eq!(name(Button::Play), "\"play\"");
        assert_eq!(serde_json::from_str::<Button>("\"ok\"").unwrap(), Button::DpadMiddle);
    }

    #[test]
    fn the_colour_keys_do_nothing_on_a_tap() {
        for b in [Button::Red, Button::Green, Button::Yellow] {
            assert_eq!(b.route(), None);
        }
    }
}
