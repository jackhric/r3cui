//! The keypad on Settings → Integrations → Global control → Key actions: which key of the photo is which `Button`, why a
//! key is locked, where the ring goes from a key, and which presses take the ring instead of doing their job. The
//! photo's key boxes belong to the UI (`Device.keys-of`); they come in as arguments.

use crate::i18n;
use crate::input::{keys, Button};
use crate::{NavKey, PhysicalKey};

/// Every key of either remote's photo, which Slint's enum does not list for Rust.
pub(crate) const KEYS: [PhysicalKey; 23] = {
    use PhysicalKey as K;
    [K::Back, K::Home, K::Power, K::Voice, K::VolumeUp, K::VolumeDown, K::ChannelUp, K::ChannelDown, K::Up, K::Down, K::Left, K::Right, K::Ok, K::Mute, K::Record, K::Stop, K::Menu, K::Prev, K::Play, K::Next, K::Red, K::Green, K::Yellow]
};

/// The button a key of the photo is. Power and Voice are r3cui's own and not `Button`s; `none` is no key.
pub(crate) fn button_of(key: PhysicalKey) -> Option<Button> {
    use PhysicalKey as K;
    Some(match key {
        K::None | K::Power | K::Voice => return None,
        K::Back => Button::Back,
        K::Home => Button::Home,
        K::VolumeUp => Button::VolumeUp,
        K::VolumeDown => Button::VolumeDown,
        K::ChannelUp => Button::ChannelUp,
        K::ChannelDown => Button::ChannelDown,
        K::Up => Button::DpadUp,
        K::Down => Button::DpadDown,
        K::Left => Button::DpadLeft,
        K::Right => Button::DpadRight,
        K::Ok => Button::DpadMiddle,
        K::Mute => Button::Mute,
        K::Record => Button::Record,
        K::Stop => Button::Stop,
        K::Menu => Button::Menu,
        K::Prev => Button::Prev,
        K::Play => Button::Play,
        K::Next => Button::Next,
        K::Red => Button::Red,
        K::Green => Button::Green,
        K::Yellow => Button::Yellow,
    })
}

pub(crate) fn key_of(button: Button) -> PhysicalKey {
    use PhysicalKey as K;
    match button {
        Button::Back => K::Back,
        Button::Home => K::Home,
        Button::Menu => K::Menu,
        Button::DpadUp => K::Up,
        Button::DpadDown => K::Down,
        Button::DpadLeft => K::Left,
        Button::DpadRight => K::Right,
        Button::DpadMiddle => K::Ok,
        Button::VolumeUp => K::VolumeUp,
        Button::VolumeDown => K::VolumeDown,
        Button::Mute => K::Mute,
        Button::ChannelUp => K::ChannelUp,
        Button::ChannelDown => K::ChannelDown,
        Button::Prev => K::Prev,
        Button::Play => K::Play,
        Button::Next => K::Next,
        Button::Stop => K::Stop,
        Button::Record => K::Record,
        Button::Red => K::Red,
        Button::Green => K::Green,
        Button::Yellow => K::Yellow,
    }
}

/// The button of a key the user may give an action: `Button::takes_action` says which.
pub(crate) fn settable(key: PhysicalKey) -> Option<Button> {
    button_of(key).filter(|b| b.takes_action())
}

/// Holding it used to repeat: an action takes that hold away.
pub(crate) fn repeats(button: Button) -> bool {
    matches!(button, Button::ChannelUp | Button::ChannelDown)
}

pub(crate) fn name(key: PhysicalKey) -> &'static str {
    use PhysicalKey as K;
    match key {
        K::None => "",
        K::Back => i18n::tr("Back"),
        K::Home => i18n::tr("Home"),
        K::Power => i18n::tr("Power"),
        K::Voice => i18n::tr("Voice"),
        K::VolumeUp => i18n::tr("Volume up"),
        K::VolumeDown => i18n::tr("Volume down"),
        K::ChannelUp => i18n::tr("Channel up"),
        K::ChannelDown => i18n::tr("Channel down"),
        K::Up => i18n::tr("Up"),
        K::Down => i18n::tr("Down"),
        K::Left => i18n::tr("Left"),
        K::Right => i18n::tr("Right"),
        K::Ok => i18n::tr("OK"),
        K::Mute => i18n::tr("Mute"),
        K::Record => i18n::tr("Record"),
        K::Stop => i18n::tr("Stop"),
        K::Menu => i18n::tr("Menu"),
        K::Prev => i18n::tr("Previous"),
        K::Play => i18n::tr("Play"),
        K::Next => i18n::tr("Next"),
        K::Red => i18n::tr("Red"),
        K::Green => i18n::tr("Green"),
        K::Yellow => i18n::tr("Yellow"),
    }
}

/// Why a key is not the user's to set; empty for one that is.
pub(crate) fn lock_reason(key: PhysicalKey) -> &'static str {
    use PhysicalKey as K;
    match key {
        K::Home | K::Power | K::VolumeUp | K::VolumeDown | K::Mute => i18n::tr("Belongs to Global control"),
        K::Menu => i18n::tr("Opens Settings"),
        K::Voice => i18n::tr("Push to talk"),
        K::Up | K::Down | K::Left | K::Right => i18n::tr("Moves around every screen"),
        K::None | K::Back | K::ChannelUp | K::ChannelDown | K::Ok | K::Record | K::Stop | K::Prev | K::Play | K::Next | K::Red | K::Green | K::Yellow => "",
    }
}

/// A key of the photo and its box, in photo units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub key: PhysicalKey,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl From<crate::KeyPlace> for Place {
    fn from(p: crate::KeyPlace) -> Self {
        Self { key: p.key, x: p.r#box.x, y: p.r#box.y, w: p.r#box.w, h: p.r#box.h }
    }
}

/// Every key the remote has, as the window draws it.
pub(crate) fn places(app: &crate::AppWindow) -> Vec<Place> {
    use slint::{ComponentHandle, Model};
    app.global::<crate::Device>().get_keys_of().iter().map(Place::from).collect()
}

impl Place {
    fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// How far to the side of the way a key may lie, per unit along it, and still be ahead: one that lies further across than
/// along is in another direction.
const CONE: f32 = 1.0;

/// How much a step to the side of the way counts against a key, next to a step along it: the key straight on wins over
/// one that is nearer but off to the side.
const ACROSS: f32 = 2.0;

/// The key the ring goes to from `from` in the direction of `dir`: of the keys inside a cone round that direction, the one
/// with the least distance along the way plus `ACROSS` times the distance across it, judged from the middle of each box.
/// `None` when no key is inside the cone, or for `ok` and `back`, which are not directions.
pub(crate) fn nearest(from: PhysicalKey, dir: NavKey, places: &[Place]) -> Option<PhysicalKey> {
    let (fx, fy) = places.iter().find(|p| p.key == from)?.centre();
    let ahead = |dx: f32, dy: f32| match dir {
        NavKey::Up => Some((-dy, dx)),
        NavKey::Down => Some((dy, dx)),
        NavKey::Left => Some((-dx, dy)),
        NavKey::Right => Some((dx, dy)),
        NavKey::Ok | NavKey::Back => None,
    };
    places
        .iter()
        .filter(|p| p.key != from)
        .filter_map(|p| {
            let (cx, cy) = p.centre();
            let (along, across) = ahead(cx - fx, cy - fy)?;
            (along > 0.0 && across.abs() <= CONE * along).then(|| (p.key, along + ACROSS * across.abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(key, _)| key)
}

/// The key a press of `text` takes the ring to, on the keypad. Back, Home, OK and the arrows are not here: they leave,
/// go home, open the key and move the ring, as they do everywhere.
pub(crate) fn jump_of(text: &str) -> Option<PhysicalKey> {
    let lower = text.to_lowercase();
    let key = match lower.as_str() {
        keys::POWER => PhysicalKey::Power,
        keys::INPUT => PhysicalKey::Voice,
        _ => key_of(Button::from_key(text)?),
    };
    (!matches!(key, PhysicalKey::Back | PhysicalKey::Home | PhysicalKey::Ok | PhysicalKey::Up | PhysicalKey::Down | PhysicalKey::Left | PhysicalKey::Right)).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(key: PhysicalKey, x: f32, y: f32, w: f32, h: f32) -> Place {
        Place { key, x, y, w, h }
    }

    /// A small pad: a wide key on top, a d-pad cross under it with a key at each side, and a row of three at the foot.
    fn pad() -> Vec<Place> {
        use PhysicalKey as K;
        vec![
            place(K::Home, 100.0, 0.0, 200.0, 80.0),
            place(K::VolumeUp, 0.0, 100.0, 80.0, 80.0),
            place(K::Up, 160.0, 100.0, 80.0, 80.0),
            place(K::ChannelUp, 320.0, 100.0, 80.0, 80.0),
            place(K::Left, 80.0, 200.0, 80.0, 80.0),
            place(K::Ok, 160.0, 200.0, 80.0, 80.0),
            place(K::Right, 240.0, 200.0, 80.0, 80.0),
            place(K::Down, 160.0, 300.0, 80.0, 80.0),
            place(K::Prev, 0.0, 400.0, 120.0, 80.0),
            place(K::Play, 140.0, 400.0, 120.0, 80.0),
            place(K::Next, 280.0, 400.0, 120.0, 80.0),
        ]
    }

    #[test]
    fn the_ring_goes_to_the_key_straight_on_before_one_that_is_nearer_but_to_the_side() {
        use {NavKey as N, PhysicalKey as K};
        let pad = pad();
        assert_eq!(nearest(K::Home, N::Down, &pad), Some(K::Up), "under the middle, not the volume key that is nearer the corner");
        assert_eq!(nearest(K::Up, N::Down, &pad), Some(K::Ok));
        assert_eq!(nearest(K::Ok, N::Down, &pad), Some(K::Down));
        assert_eq!(nearest(K::Down, N::Down, &pad), Some(K::Play));
        assert_eq!(nearest(K::Ok, N::Left, &pad), Some(K::Left));
        assert_eq!(nearest(K::Ok, N::Right, &pad), Some(K::Right));
        assert_eq!(nearest(K::Ok, N::Up, &pad), Some(K::Up));
        assert_eq!(nearest(K::Next, N::Up, &pad), Some(K::Right), "up from the foot's end, the nearest column above");
    }

    #[test]
    fn nothing_behind_or_level_counts_and_the_ring_stays_at_an_edge() {
        use {NavKey as N, PhysicalKey as K};
        let pad = pad();
        assert_eq!(nearest(K::Home, N::Up, &pad), None);
        assert_eq!(nearest(K::Down, N::Right, &pad), Some(K::Next), "the Right key is more above it than beside it");
        assert_eq!(nearest(K::Prev, N::Left, &pad), None, "the leftmost key has nothing to its left");
        assert_eq!(nearest(K::Prev, N::Up, &pad), Some(K::Left), "the key above it, not the farther one beyond");
        assert_eq!(nearest(K::Prev, N::Down, &pad), None);
        assert_eq!(nearest(K::Play, N::Down, &pad), None);
        assert_eq!(nearest(K::Left, N::Left, &pad), None, "a key far off to the side is no key to the left");
        assert_eq!(nearest(K::Home, N::Ok, &pad), None, "OK is not a direction");
        assert_eq!(nearest(K::Voice, N::Down, &pad), None, "a key the pad has not");
    }

    #[test]
    fn every_key_is_reached_from_every_other_by_the_arrows() {
        let pad = pad();
        let mut seen = vec![PhysicalKey::Play];
        let mut at = 0;
        while let Some(&k) = seen.get(at) {
            for dir in [NavKey::Up, NavKey::Down, NavKey::Left, NavKey::Right] {
                if let Some(to) = nearest(k, dir, &pad).filter(|to| !seen.contains(to)) {
                    seen.push(to);
                }
            }
            at += 1;
        }
        assert_eq!(seen.len(), pad.len());
    }

    #[test]
    fn a_key_and_its_button_are_each_others_and_power_and_voice_are_no_button() {
        for b in [Button::Back, Button::Home, Button::Menu, Button::DpadUp, Button::DpadDown, Button::DpadLeft, Button::DpadRight, Button::DpadMiddle, Button::VolumeUp, Button::VolumeDown, Button::Mute, Button::ChannelUp, Button::ChannelDown, Button::Prev, Button::Play, Button::Next, Button::Stop, Button::Record, Button::Red, Button::Green, Button::Yellow] {
            assert_eq!(button_of(key_of(b)), Some(b));
        }
        assert_eq!((button_of(PhysicalKey::Power), button_of(PhysicalKey::Voice), button_of(PhysicalKey::None)), (None, None, None));
        assert_eq!(KEYS.iter().filter(|k| button_of(**k).is_some()).count(), 21);
    }

    #[test]
    fn a_locked_key_says_why_and_a_free_one_does_not() {
        for key in KEYS {
            assert_eq!(lock_reason(key).is_empty(), settable(key).is_some(), "{key:?}");
            assert!(!name(key).is_empty());
        }
        assert_eq!(lock_reason(PhysicalKey::Mute), lock_reason(PhysicalKey::Home));
        assert_ne!(lock_reason(PhysicalKey::Menu), lock_reason(PhysicalKey::Voice));
    }

    #[test]
    fn a_press_jumps_unless_it_leaves_goes_home_opens_or_moves() {
        use PhysicalKey as K;
        let text = |b: Button| b.key_text().to_string();
        assert_eq!(jump_of(&text(Button::ChannelUp)), Some(K::ChannelUp));
        assert_eq!(jump_of(&text(Button::Play)), Some(K::Play));
        assert_eq!(jump_of(&text(Button::Red)), Some(K::Red));
        assert_eq!(jump_of(&text(Button::Mute)), Some(K::Mute));
        assert_eq!(jump_of(&text(Button::VolumeUp)), Some(K::VolumeUp));
        assert_eq!(jump_of(&text(Button::Menu)), Some(K::Menu));
        assert_eq!(jump_of(&keys::POWER.to_uppercase()), Some(K::Power));
        assert_eq!(jump_of(keys::INPUT), Some(K::Voice));
        for b in [Button::Back, Button::Home, Button::DpadMiddle, Button::DpadUp, Button::DpadDown, Button::DpadLeft, Button::DpadRight] {
            assert_eq!(jump_of(&text(b)), None, "{b:?}");
        }
        assert_eq!(jump_of("q"), None);
    }

    #[test]
    fn only_the_channel_keys_lose_a_repeating_hold() {
        let all: Vec<Button> = KEYS.into_iter().filter_map(button_of).filter(|b| repeats(*b)).collect();
        assert_eq!(all, [Button::ChannelUp, Button::ChannelDown]);
    }

    fn reached_from_ok(model: crate::RemoteModel) {
        use slint::ComponentHandle;
        i_slint_backend_testing::init_no_event_loop();
        let app = crate::AppWindow::new().unwrap();
        app.global::<crate::Sys>().set_model(model);
        let pad = places(&app);
        assert!(pad.len() >= 20);
        let mut seen = vec![PhysicalKey::Ok];
        let mut at = 0;
        while let Some(&k) = seen.get(at) {
            for dir in [NavKey::Up, NavKey::Down, NavKey::Left, NavKey::Right] {
                if let Some(to) = nearest(k, dir, &pad).filter(|to| !seen.contains(to)) {
                    seen.push(to);
                }
            }
            at += 1;
        }
        let missed: Vec<_> = pad.iter().map(|p| p.key).filter(|k| !seen.contains(k)).collect();
        assert!(missed.is_empty(), "not reached from OK by the arrows: {missed:?}");
    }

    #[test]
    fn every_key_of_the_remote_3_is_reached_from_ok_by_the_arrows() {
        reached_from_ok(crate::RemoteModel::Remote3);
    }

    #[test]
    fn every_key_of_the_remote_two_is_reached_from_ok_by_the_arrows() {
        reached_from_ok(crate::RemoteModel::RemoteTwo);
    }
}
