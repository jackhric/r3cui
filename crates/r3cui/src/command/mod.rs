//! The one command language: a line such as `hold home 900` or `page menu`, the same in a steps file (`--steps`,
//! `--record`) and over the network (r3ctl). `table.rs` defines each command once (name, arguments, summary, where it
//! may run); the parser, `help` and the shell's completion all come from it. A command that takes time expands into a
//! timeline of [`Do`]s, which `exec.rs` performs on the window, so a line has finished before the next one starts.

mod exec;
mod table;

pub(crate) use exec::{execute, Outcome};
#[cfg(feature = "preview")]
pub(crate) use exec::{open_keyboard, perform, Ctx, Flow};
pub(crate) use table::{help, parse, Place};

use crate::app::flags::Flag;
use crate::hardware::audio::Sound;
use crate::input::{keys, Button};
use crate::{InputKind, PageId};
use r3ctl::HardKey;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{LogicalPosition, SharedString};
use std::path::PathBuf;
use std::time::Duration;

/// How long a tap holds, a key's or a finger's.
const TAP: Duration = Duration::from_millis(80);
/// A swipe's finger moves this often.
const SWIPE_STEP: Duration = Duration::from_millis(16);
const DEFAULT_SWIPE: Duration = Duration::from_millis(250);
/// Between two keys tapped out by `type`, about a quick finger's pace.
const TYPING: Duration = Duration::from_millis(260);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    pub x: f32,
    pub y: f32,
}

/// A hard key. Power is only for a steps file: switching the remote off stays a physical act over the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    Hard(HardKey),
    Power,
}

impl Key {
    const POWER_NAME: &'static str = "power";

    fn from_name(name: &str) -> Option<Self> {
        if name == Self::POWER_NAME {
            return Some(Self::Power);
        }
        HardKey::from_name(name).map(Self::Hard)
    }

    /// The text the key arrives in the window as, the same as from evdev.
    fn text(self) -> SharedString {
        let button = |b: Button| b.key_text();
        let Self::Hard(key) = self else { return keys::POWER.into() };
        match key {
            HardKey::Back => button(Button::Back),
            HardKey::Home => keys::HOME.into(),
            HardKey::Menu => button(Button::Menu),
            HardKey::Up => button(Button::DpadUp),
            HardKey::Down => button(Button::DpadDown),
            HardKey::Left => button(Button::DpadLeft),
            HardKey::Right => button(Button::DpadRight),
            HardKey::Ok => button(Button::DpadMiddle),
            HardKey::VolumeUp => button(Button::VolumeUp),
            HardKey::VolumeDown => button(Button::VolumeDown),
            HardKey::Mute => button(Button::Mute),
            HardKey::ChannelUp => button(Button::ChannelUp),
            HardKey::ChannelDown => button(Button::ChannelDown),
            HardKey::Prev => button(Button::Prev),
            HardKey::Play => button(Button::Play),
            HardKey::Next => button(Button::Next),
            HardKey::Stop => button(Button::Stop),
            HardKey::Record => button(Button::Record),
            HardKey::Red => button(Button::Red),
            HardKey::Green => button(Button::Green),
            HardKey::Yellow => button(Button::Yellow),
            HardKey::Voice => keys::INPUT.into(),
        }
    }

    fn pressed(self) -> Do {
        Do::Input(WindowEvent::KeyPressed { text: self.text() })
    }

    fn released(self) -> Do {
        Do::Input(WindowEvent::KeyReleased { text: self.text() })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Command {
    Wait(Duration),
    Tap(Key),
    Hold(Key, Duration),
    Press(Key),
    Release(Key),
    Touch(Point),
    Swipe { from: Point, to: Point, time: Duration },
    Slide(i32),
    Type(String),
    KbTap(String),
    TypeFile(PathBuf),
    Page(PageId),
    Keyboard(InputKind),
    Onboarding,
    Boot,
    Awake,
    /// The remote on its charger or off it, as far as the screen knows: for seeing the charging overlay.
    Charger(bool),
    State,
    Screenshot,
    /// Every flag as it stands, after setting one if asked.
    Flag(Option<(Flag, bool)>),
    /// The web configurator's kept PIN, after setting it if asked.
    Pin(Option<String>),
    /// What the sound card is and takes.
    Audio,
    /// One of r3cui's sounds, played now at this volume (0 to 1) after this much silence, whatever the sound setting
    /// says.
    Sound(Sound, f32, Duration),
    /// A climbing tone at this volume, this long.
    Sweep(f32, Duration),
    Snap(String),
    Quit,
}

macro_rules! kinds {
    ($($kind:ident),* $(,)?) => {
        /// A command without its arguments: what the table has one entry for.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Kind { $($kind),* }

        #[cfg(test)]
        impl Kind {
            pub(crate) const ALL: &'static [Kind] = &[$(Kind::$kind),*];
        }
    };
}

kinds!(Wait, Tap, Hold, Press, Release, Touch, Swipe, Slide, Type, KbTap, TypeFile, Page, Keyboard, Onboarding, Boot, Awake, Charger, State, Screenshot, Flag, Pin, Audio, Sound, Sweep, Snap, Quit);

/// One thing done to the window, after waiting `Duration`.
pub(crate) type Step = (Duration, Do);

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Do {
    /// Nothing: the time before it is the step.
    Nop,
    Input(WindowEvent),
    Slide(i32),
    /// One keyboard key, by its label; the keyboard's mode is switched first if it isn't showing.
    KbTap(String),
    /// Every character of a file, as `type` would, read when the step comes.
    TypeFile(PathBuf),
    Page(PageId),
    Keyboard(InputKind),
    Onboarding,
    Boot,
    Awake,
    Charger(bool),
    Snap(String),
    Quit,
}

impl Do {
    /// Input the remote's own keys and screen would deliver, and what is only worth showing on a lit screen: an asleep
    /// remote is woken for it first.
    pub(crate) fn wakes(&self) -> bool {
        matches!(self, Self::Input(_) | Self::Slide(_) | Self::Boot)
    }
}

impl Command {
    pub(crate) fn kind(&self) -> Kind {
        match self {
            Self::Wait(_) => Kind::Wait,
            Self::Tap(_) => Kind::Tap,
            Self::Hold(..) => Kind::Hold,
            Self::Press(_) => Kind::Press,
            Self::Release(_) => Kind::Release,
            Self::Touch(_) => Kind::Touch,
            Self::Swipe { .. } => Kind::Swipe,
            Self::Slide(_) => Kind::Slide,
            Self::Type(_) => Kind::Type,
            Self::KbTap(_) => Kind::KbTap,
            Self::TypeFile(_) => Kind::TypeFile,
            Self::Page(_) => Kind::Page,
            Self::Keyboard(_) => Kind::Keyboard,
            Self::Onboarding => Kind::Onboarding,
            Self::Boot => Kind::Boot,
            Self::Awake => Kind::Awake,
            Self::Charger(_) => Kind::Charger,
            Self::State => Kind::State,
            Self::Screenshot => Kind::Screenshot,
            Self::Flag(_) => Kind::Flag,
            Self::Pin(_) => Kind::Pin,
            Self::Audio => Kind::Audio,
            Self::Sound(..) => Kind::Sound,
            Self::Sweep(..) => Kind::Sweep,
            Self::Snap(_) => Kind::Snap,
            Self::Quit => Kind::Quit,
        }
    }

    fn presses_power(&self) -> bool {
        matches!(self, Self::Tap(Key::Power) | Self::Hold(Key::Power, _) | Self::Press(Key::Power) | Self::Release(Key::Power))
    }

    /// What it does to the window, with the time before each part. A query (`state`, `screenshot`) has none.
    pub(crate) fn timeline(&self) -> Vec<Step> {
        let now = Duration::ZERO;
        match self {
            Self::Wait(time) => vec![(*time, Do::Nop)],
            Self::Tap(key) => vec![(now, key.pressed()), (TAP, key.released())],
            Self::Hold(key, time) => vec![(now, key.pressed()), (*time, key.released())],
            Self::Press(key) => vec![(now, key.pressed())],
            Self::Release(key) => vec![(now, key.released())],
            Self::Touch(at) => swipe(*at, *at, TAP),
            Self::Swipe { from, to, time } => swipe(*from, *to, *time),
            Self::Slide(steps) => vec![(now, Do::Slide(*steps))],
            Self::Type(text) => text.chars().enumerate().map(|(i, c)| (if i == 0 { now } else { TYPING }, Do::KbTap(c.to_string()))).collect(),
            Self::KbTap(label) => vec![(now, Do::KbTap(label.clone()))],
            Self::TypeFile(path) => vec![(now, Do::TypeFile(path.clone()))],
            Self::Page(page) => vec![(now, Do::Page(*page))],
            Self::Keyboard(kind) => vec![(now, Do::Keyboard(*kind))],
            Self::Onboarding => vec![(now, Do::Onboarding)],
            Self::Boot => vec![(now, Do::Boot)],
            Self::Awake => vec![(now, Do::Awake)],
            Self::Charger(on) => vec![(now, Do::Charger(*on))],
            Self::Snap(name) => vec![(now, Do::Snap(name.clone()))],
            Self::Quit => vec![(now, Do::Quit)],
            Self::State | Self::Screenshot | Self::Flag(_) | Self::Pin(_) | Self::Audio | Self::Sound(..) | Self::Sweep(..) => Vec::new(),
        }
    }
}

fn swipe(from: Point, to: Point, time: Duration) -> Vec<Step> {
    let at = |p: Point| LogicalPosition::new(p.x, p.y);
    let button = PointerEventButton::Left;
    let pointer = Do::Input;
    let steps = (time.as_millis() / SWIPE_STEP.as_millis()).max(1) as u32;
    let mut out = vec![
        (Duration::ZERO, pointer(WindowEvent::PointerMoved { position: at(from) })),
        (Duration::ZERO, pointer(WindowEvent::PointerPressed { position: at(from), button })),
    ];
    for s in 1..=steps {
        let f = s as f32 / steps as f32;
        let here = Point { x: from.x + (to.x - from.x) * f, y: from.y + (to.y - from.y) * f };
        out.push((SWIPE_STEP, pointer(WindowEvent::PointerMoved { position: at(here) })));
    }
    out.push((Duration::ZERO, pointer(WindowEvent::PointerReleased { position: at(to), button })));
    out.push((Duration::ZERO, pointer(WindowEvent::PointerExited)));
    out
}
