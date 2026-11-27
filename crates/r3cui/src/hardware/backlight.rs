//! Key backlight: the keypad in one colour, with the power key able to stand alone.
//!
//! The hardware lights the keys in 12 zones (`ZONE_1`..`ZONE_12`) that can each hold a colour, but
//! light bleeds badly between most of them, so the app mostly treats them as two groups: the power zone,
//! which is cleanly separate, and everything else.
//!
//! - Normally every key shows the interface accent, which follows the input.
//! - While the power key is held, only it is lit: red to turn off, green to turn on.
//! - With the power off, only the power key is lit, so it is clear what to hold.
//! - Another program (a driver's key light) can replace the colour or switch the keys off ([`KeyLight`]).
//! - During the first-run tour the keys show a rainbow flowing down the keypad on the welcome page and
//!   white after it ([`Tour`]).
//!
//! ```ignore
//! let keys = Backlight::start(core);                         // once per core connection
//! keys.show(Keys::all(Rgb(232, 52, 58)).into());             // repeats are not re-sent
//! keys.show(Light::Rainbow);                                 // animated here, on the wall clock
//! ```
//!
//! Things about the core's `set_button_cfg` worth knowing: it accepts unknown zone names without
//! lighting anything, and it only repaints the zones an update names. It also dims the keys by
//! itself when the remote idles, and on waking restores only the zones it was last given, so
//! every change of power mode calls for a full repaint ([`Backlight::repaint`]). It has no fade of
//! its own, so colour changes are crossfaded here by sending the colours in between ([`FADE`]).
//! One message carries one colour, so a frame costs a message per distinct colour among the zones that
//! changed; the rainbow is quantised into [`BANDS`] colours and paced by [`PER_MESSAGE`].

use crate::Control;
use crate::Sys;
use crate::{AppWindow, Onboard, OnboardStep, Theme};
use r3cui_sdk::api::{KeyLight, KeyMode};
use serde_json::json;
use slint::ComponentHandle;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// How long the keys take to crossfade to a new frame.
pub const FADE: Duration = Duration::from_millis(320);
const FADE_TICK: Duration = Duration::from_millis(40);
/// What one message to the core is allowed to cost in time; a frame of many colours is spread over it.
const PER_MESSAGE: Duration = Duration::from_millis(16);
const RETRY: Duration = Duration::from_secs(1);

const RAINBOW_PERIOD: f32 = 6.0;
/// How many turns of the hue wheel fit down the keypad.
const RAINBOW_SPREAD: f32 = 1.0;
/// Zones whose centres are this close share a colour, so a rainbow frame is [`BANDS`] messages, not 12.
const BAND_HEIGHT: f32 = 1.75;
const BANDS: u8 = 5;
const GRID_HEIGHT: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const OFF: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(0xFF, 0xFF, 0xFF);
    pub const RED: Rgb = Rgb(0xE8, 0x34, 0x3A);
    pub const GREEN: Rgb = Rgb(0x3D, 0xDC, 0x84);

    fn mix(self, to: Rgb, t: f32) -> Rgb {
        let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgb(ch(self.0, to.0), ch(self.1, to.1), ch(self.2, to.2))
    }

    /// A fully saturated colour at `turns` around the hue wheel.
    fn hue(turns: f32) -> Rgb {
        let h = turns.rem_euclid(1.0) * 6.0;
        let rising = (h.fract() * 255.0).round() as u8;
        let falling = 255 - rising;
        match h as u8 {
            0 => Rgb(255, rising, 0),
            1 => Rgb(falling, 255, 0),
            2 => Rgb(0, 255, rising),
            3 => Rgb(0, falling, 255),
            4 => Rgb(rising, 0, 255),
            _ => Rgb(255, 0, falling),
        }
    }
}

/// A backlight zone's place on the 8x8 button grid (`/cfg/device/button_layout`; x right, y down).
// The whole layout is kept as the core reports it; only the rows drive the rainbow.
#[allow(dead_code)]
pub struct Zone {
    pub x: u8,
    pub y: u8,
    pub w: u8,
    pub h: u8,
}

const fn zone(x: u8, y: u8, w: u8, h: u8) -> Zone {
    Zone { x, y, w, h }
}

/// `ZONE_1`..`ZONE_12`, in order.
pub const LAYOUT: [Zone; 12] = [
    zone(2, 0, 4, 1),
    zone(0, 1, 2, 2),
    zone(3, 2, 2, 1),
    zone(6, 1, 2, 2),
    zone(1, 3, 2, 1),
    zone(5, 3, 2, 1),
    zone(3, 4, 2, 1),
    zone(0, 5, 2, 1),
    zone(6, 5, 2, 1),
    zone(0, 6, 2, 2),
    zone(2, 6, 4, 2),
    zone(6, 6, 2, 2),
];

/// The zone under the power key. It also covers channel up.
pub const POWER_ZONE: u8 = 4;

/// One colour per zone, `ZONE_1` first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zones(pub [Rgb; LAYOUT.len()]);

impl Zones {
    pub const OFF: Zones = Zones([Rgb::OFF; LAYOUT.len()]);

    /// Part way from `self` to `to`, eased in and out, zone by zone.
    fn mix(self, to: Zones, t: f32) -> Zones {
        let t = t * t * (3.0 - 2.0 * t);
        Zones(std::array::from_fn(|i| self.0[i].mix(to.0[i], t)))
    }

    /// The colour of zone `n` (1-based, as the core names them).
    pub fn zone(&self, n: u8) -> Rgb {
        self.0[n as usize - 1]
    }
}

/// The rainbow `t` seconds in: each colour keeps moving down the keypad.
pub fn rainbow(t: f32) -> Zones {
    Zones(std::array::from_fn(|i| {
        let z = &LAYOUT[i];
        let centre = z.y as f32 + z.h as f32 / 2.0;
        let band = (centre / BAND_HEIGHT).round().min((BANDS - 1) as f32);
        Rgb::hue(t / RAINBOW_PERIOD - band * BAND_HEIGHT / GRID_HEIGHT * RAINBOW_SPREAD)
    }))
}

/// The keypad: the power key's zone, and all the others together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    pub power: Rgb,
    pub rest: Rgb,
}

impl Keys {
    pub const OFF: Keys = Keys::all(Rgb::OFF);

    pub const fn all(colour: Rgb) -> Self {
        Self { power: colour, rest: colour }
    }

    pub fn zones(self) -> Zones {
        Zones(std::array::from_fn(|i| if i + 1 == POWER_ZONE as usize { self.power } else { self.rest }))
    }
}

/// What the keys are asked to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Keys(Keys),
    Rainbow,
}

impl From<Keys> for Light {
    fn from(keys: Keys) -> Self {
        Light::Keys(keys)
    }
}

impl Light {
    /// The frame at `t` seconds on the clock the caller keeps; only the rainbow depends on it.
    pub fn zones(self, t: f32) -> Zones {
        match self {
            Light::Keys(keys) => keys.zones(),
            Light::Rainbow => rainbow(t),
        }
    }
}

/// What is on the keys now: crossfades from the last frame shown to whatever is asked, zone by zone.
/// The same on the remote and in the preview, so a recording shows what the hardware does.
pub struct Fader {
    light: Option<Light>,
    from: Zones,
    shown: Zones,
    since: f32,
    settled: bool,
}

impl Fader {
    /// Nothing is known about the keys: the first frame is shown as it is.
    pub fn new() -> Self {
        Self { light: None, from: Zones::OFF, shown: Zones::OFF, since: 0.0, settled: false }
    }

    #[cfg(feature = "preview")]
    /// The keys are dark: the first frame fades up from there.
    pub fn dark() -> Self {
        Self { light: Some(Light::Keys(Keys::OFF)), settled: true, ..Self::new() }
    }

    /// Forget the fade in progress: the next frame is shown as it is.
    pub fn snap(&mut self) {
        self.light = None;
    }

    pub fn frame(&mut self, light: Light, now: f32) -> Zones {
        let target = light.zones(now);
        if self.light != Some(light) {
            self.from = if self.light.is_some() { self.shown } else { target };
            self.light = Some(light);
            self.since = now;
        }
        let k = ((now - self.since) / FADE.as_secs_f32()).clamp(0.0, 1.0);
        self.shown = self.from.mix(target, k);
        self.settled = k >= 1.0 && matches!(light, Light::Keys(_));
        self.shown
    }

    #[cfg(feature = "preview")]
    /// The frame for `light` with no fade.
    pub fn jump(&mut self, light: Light, now: f32) -> Zones {
        self.snap();
        let zones = self.frame(light, now);
        self.from = zones;
        self.settled = matches!(light, Light::Keys(_));
        zones
    }

    /// Nothing will change until the request does.
    pub fn settled(&self) -> bool {
        self.settled
    }
}

impl Default for Fader {
    fn default() -> Self {
        Self::new()
    }
}

/// Handle to the task that keeps the remote's keys showing the latest request.
#[derive(Clone)]
pub struct Backlight(Arc<watch::Sender<(Light, u64)>>);

impl Backlight {
    pub fn start(core: crate::coreapi::Core) -> Self {
        let (tx, mut wanted) = watch::channel((Light::Keys(Keys::OFF), 0u64));
        tokio::spawn(async move {
            let origin = Instant::now();
            let mut fader = Fader::new();
            // What the core is believed to show; unknown after a failure or a power-mode change.
            let mut painted: Option<Zones> = None;
            let mut last_generation = 0u64;
            loop {
                let (light, generation) = *wanted.borrow_and_update();
                if generation != last_generation {
                    last_generation = generation;
                    painted = None;
                    fader.snap();
                }
                let frame = fader.frame(light, origin.elapsed().as_secs_f32());
                let started = Instant::now();
                let pause = match paint_zones(&core, painted, frame).await {
                    Some(sent) => {
                        painted = Some(frame);
                        (PER_MESSAGE * sent as u32).max(FADE_TICK)
                    }
                    None => {
                        painted = None;
                        RETRY
                    }
                };
                if fader.settled() && painted.is_some() {
                    if wanted.changed().await.is_err() {
                        break;
                    }
                } else {
                    tokio::select! {
                        changed = wanted.changed() => if changed.is_err() { break },
                        _ = tokio::time::sleep(pause.saturating_sub(started.elapsed())) => {}
                    }
                }
            }
        });
        Self(Arc::new(tx))
    }

    pub fn show(&self, light: Light) {
        self.0.send_if_modified(|(l, _)| std::mem::replace(l, light) != light);
    }

    /// Paint every zone again, whatever the core is believed to show.
    pub fn repaint(&self) {
        self.0.send_modify(|(_, generation)| *generation += 1);
    }
}

/// The zones of `frame` that differ from `painted` (all when it is unknown), grouped by colour.
fn changed_groups(painted: Option<Zones>, frame: Zones) -> Vec<(Rgb, Vec<u8>)> {
    let mut groups: Vec<(Rgb, Vec<u8>)> = Vec::new();
    for n in 1..=LAYOUT.len() as u8 {
        let colour = frame.zone(n);
        if painted.is_some_and(|p| p.zone(n) == colour) {
            continue;
        }
        match groups.iter_mut().find(|(c, _)| *c == colour) {
            Some((_, zones)) => zones.push(n),
            None => groups.push((colour, vec![n])),
        }
    }
    groups
}

/// Paints the zones that differ from `painted`, one message per colour; how many were sent, or `None`
/// if the core refused one.
async fn paint_zones(core: &crate::coreapi::Core, painted: Option<Zones>, frame: Zones) -> Option<usize> {
    let groups = changed_groups(painted, frame);
    let mut ok = true;
    for (colour, zones) in &groups {
        let names: Vec<String> = zones.iter().map(|z| format!("ZONE_{z}")).collect();
        let cfg = json!({ "static_color": { "rgb": [colour.0, colour.1, colour.2], "zones": names } });
        ok &= matches!(core.request("set_button_cfg", cfg).await, Ok(r) if r.is_ok());
    }
    ok.then_some(groups.len())
}

static REQUESTED: Mutex<Option<KeyLight>> = Mutex::new(None);

/// Record what another program last asked of the keys; the next request takes it into account.
pub fn set_requested(light: KeyLight) {
    *REQUESTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(light);
}

/// What decides the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiState {
    pub awake: bool,
    pub power_on: bool,
    /// While the power key is held: `Some(true)` turning off, `Some(false)` turning on.
    pub power_hold: Option<bool>,
    pub requested: KeyLight,
    pub tour: Tour,
}

/// Where the first-run tour is, for the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tour {
    Off,
    Welcome,
    Later,
}

/// UI thread only.
pub fn observe(app: &AppWindow) -> (UiState, Rgb) {
    let accent = app.global::<Theme>().get_accent();
    let onboard = app.global::<Onboard>();
    let tour = match (onboard.get_active(), onboard.get_step()) {
        (false, _) => Tour::Off,
        (true, OnboardStep::Welcome) => Tour::Welcome,
        (true, _) => Tour::Later,
    };
    let state = UiState {
        awake: app.global::<Sys>().get_lit(),
        power_on: app.global::<Control>().get_power_on(),
        power_hold: app.get_power_overlay().then(|| app.get_power_turning_off()),
        requested: REQUESTED.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_default(),
        tour,
    };
    (state, Rgb(accent.red(), accent.green(), accent.blue()))
}

/// The policy: what the keys show for the current state.
pub fn light_for(s: UiState, accent: Rgb) -> Light {
    if !s.awake || s.requested.mode == KeyMode::Off {
        return Keys::OFF.into();
    }
    match s.power_hold {
        Some(turning_off) => Keys { power: if turning_off { Rgb::RED } else { Rgb::GREEN }, rest: Rgb::OFF }.into(),
        // Everything is off, and holding power is the way back.
        None if !s.power_on => Keys { power: Rgb::GREEN, rest: Rgb::OFF }.into(),
        None => match s.tour {
            Tour::Welcome => Light::Rainbow,
            Tour::Later => Keys::all(Rgb::WHITE).into(),
            Tour::Off => Keys::all(match (s.requested.mode, s.requested.colour) {
                (KeyMode::Custom, Some((r, g, b))) => Rgb(r, g, b),
                _ => accent,
            })
            .into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCENT: Rgb = Rgb(10, 20, 30);

    fn state() -> UiState {
        UiState { awake: true, power_on: true, power_hold: None, requested: KeyLight::default(), tour: Tour::Off }
    }

    fn keys_for(s: UiState, accent: Rgb) -> Keys {
        match light_for(s, accent) {
            Light::Keys(keys) => keys,
            Light::Rainbow => panic!("a rainbow, not keys"),
        }
    }

    #[test]
    fn crossfades_ease_between_the_two_colours() {
        let (from, to) = (Keys::all(Rgb(232, 52, 58)).zones(), Keys::all(Rgb(46, 123, 255)).zones());
        assert_eq!(from.mix(to, 0.0), from);
        assert_eq!(from.mix(to, 1.0), to);
        assert_eq!(from.mix(to, 0.5).zone(1), Rgb(139, 88, 157));
        assert!(from.mix(to, 0.1).zone(1).0 > 220, "eased: slow to leave the first colour");
    }

    #[test]
    fn follows_the_accent_and_goes_dark_asleep() {
        assert_eq!(keys_for(state(), ACCENT), Keys::all(ACCENT));
        assert_eq!(keys_for(UiState { awake: false, ..state() }, ACCENT), Keys::OFF);
    }

    #[test]
    fn holding_power_lights_only_the_power_key() {
        let off = keys_for(UiState { power_hold: Some(true), ..state() }, ACCENT);
        assert_eq!(off, Keys { power: Rgb::RED, rest: Rgb::OFF });
        let on = keys_for(UiState { power_hold: Some(false), power_on: false, ..state() }, ACCENT);
        assert_eq!(on, Keys { power: Rgb::GREEN, rest: Rgb::OFF });
    }

    #[test]
    fn with_the_power_off_only_the_power_key_is_lit() {
        assert_eq!(keys_for(UiState { power_on: false, ..state() }, ACCENT), Keys { power: Rgb::GREEN, rest: Rgb::OFF });
    }

    #[test]
    fn a_requested_light_can_override_or_switch_off() {
        let blue = Some((0, 0, 200));
        let custom = KeyLight { mode: KeyMode::Custom, colour: blue };
        assert_eq!(keys_for(UiState { requested: custom, ..state() }, ACCENT), Keys::all(Rgb(0, 0, 200)));
        assert_eq!(keys_for(UiState { requested: custom, power_hold: Some(true), ..state() }, ACCENT).power, Rgb::RED);
        // Custom with the light off, or Follow with it on, both mean the remote's own colour.
        assert_eq!(keys_for(UiState { requested: KeyLight { mode: KeyMode::Custom, colour: None }, ..state() }, ACCENT), Keys::all(ACCENT));
        assert_eq!(keys_for(UiState { requested: KeyLight { mode: KeyMode::Follow, colour: blue }, ..state() }, ACCENT), Keys::all(ACCENT));
        let off = KeyLight { mode: KeyMode::Off, colour: blue };
        assert_eq!(keys_for(UiState { requested: off, power_hold: Some(true), ..state() }, ACCENT), Keys::OFF);
    }

    #[test]
    fn the_tour_shows_a_rainbow_on_welcome_and_white_after() {
        let tour = |tour| light_for(UiState { tour, ..state() }, ACCENT);
        assert_eq!(tour(Tour::Welcome), Light::Rainbow);
        assert_eq!(tour(Tour::Later), Light::Keys(Keys::all(Rgb::WHITE)));
        assert_eq!(tour(Tour::Off), Light::Keys(Keys::all(ACCENT)));
    }

    #[test]
    fn asleep_and_power_hold_still_win_over_the_tour() {
        let s = UiState { tour: Tour::Welcome, ..state() };
        assert_eq!(light_for(UiState { awake: false, ..s }, ACCENT), Light::Keys(Keys::OFF));
        let off = KeyLight { mode: KeyMode::Off, colour: None };
        assert_eq!(light_for(UiState { requested: off, ..s }, ACCENT), Light::Keys(Keys::OFF));
        let held = light_for(UiState { power_hold: Some(true), tour: Tour::Later, ..state() }, ACCENT);
        assert_eq!(held, Light::Keys(Keys { power: Rgb::RED, rest: Rgb::OFF }));
    }

    #[test]
    fn the_layout_has_no_overlapping_zones() {
        let cells: Vec<(u8, u8)> =
            LAYOUT.iter().flat_map(|z| (z.x..z.x + z.w).flat_map(move |x| (z.y..z.y + z.h).map(move |y| (x, y)))).collect();
        let mut unique = cells.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(cells.len(), unique.len());
        assert!(cells.iter().all(|&(x, y)| x < 8 && y < 8));
    }

    #[test]
    fn the_rainbow_moves_down_the_keypad_and_costs_a_message_per_band() {
        let (a, b) = (rainbow(0.0), rainbow(1.0));
        assert_ne!(a, b);
        assert_ne!(a.zone(1), a.zone(11), "top and bottom differ");
        assert_eq!(a.zone(10), a.zone(12), "a row shares its colour");
        assert_eq!(changed_groups(None, a).len(), BANDS as usize);
        assert_eq!(rainbow(RAINBOW_PERIOD), rainbow(0.0), "a full trip through the hues");
    }

    #[test]
    fn zones_are_grouped_by_colour_and_only_the_changed_ones_sent() {
        let keys = Keys { power: Rgb::GREEN, rest: Rgb::OFF }.zones();
        let groups = changed_groups(None, keys);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups.iter().find(|(c, _)| *c == Rgb::GREEN).map(|(_, z)| z.clone()), Some(vec![POWER_ZONE]));
        assert!(changed_groups(Some(keys), keys).is_empty());
        let white = Keys::all(Rgb::WHITE).zones();
        let groups = changed_groups(Some(keys), white);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].1.len(), LAYOUT.len());
    }

    #[test]
    fn a_fade_from_the_rainbow_ends_at_the_target() {
        let mut fader = Fader::new();
        fader.frame(Light::Rainbow, 0.0);
        let white = Light::Keys(Keys::all(Rgb::WHITE));
        let first = fader.frame(white, 1.0);
        assert_eq!(first, rainbow(0.0), "starts from the frame last shown");
        let mid = fader.frame(white, 1.0 + FADE.as_secs_f32() / 2.0);
        assert!(mid.0.iter().all(|c| *c != Rgb::WHITE));
        assert!(!fader.settled());
        assert_eq!(fader.frame(white, 2.0), Keys::all(Rgb::WHITE).zones());
        assert!(fader.settled());
    }
}
