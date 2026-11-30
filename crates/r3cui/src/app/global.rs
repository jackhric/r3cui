//! Global control as the screen shows it: the volume and input the host reports, with what was asked here shown
//! until the device confirms it (it can take seconds, and a minute to come on), and the volume scale.

use crate::app::model::{InputEntry, NoInputs, Reach, Source};
use crate::app::swatch;
use crate::marks;
use crate::app::optimistic::Optimistic;
use r3cui_sdk::api::{Health, PowerIntent, SourceIntent, Sources, Status, Volume, VolumeIntent};
use crate::host::{Host, Input, Role};
use std::time::Duration;

/// How long the slider's level wins outright, and the longest it is shown while the device hasn't reported it.
const SLIDER_HOLD: Duration = Duration::from_millis(1500);
const SLIDER_SETTLE: Duration = Duration::from_secs(6);
/// How long an input picked here is shown before the device's own report wins again.
const SWITCH_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a power change made here is believed before the device's own report wins again.
const POWER_TIMEOUT: Duration = Duration::from_secs(120);

pub(crate) struct Global {
    volume: Optimistic<i32>,
    input: Optimistic<String>,
    /// The input the device last reported, to tell when it moves on its own.
    seen: Option<String>,
    power: Optimistic<bool>,
    /// So a second double tap undoes the first even before the device reports.
    mute: Optimistic<bool>,
}

/// What the screen shows of global control.
#[derive(Debug, Clone, Default)]
pub(crate) struct View {
    pub(crate) volume: i32,
    pub(crate) volume_max: i32,
    pub(crate) muted: bool,
    /// The input on now, by id.
    pub(crate) input: String,
    /// An input picked here that the device hasn't confirmed yet.
    pub(crate) switching: bool,
    pub(crate) on: bool,
}

impl Default for Global {
    fn default() -> Self {
        Self {
            volume: Optimistic::new(SLIDER_HOLD, SLIDER_SETTLE),
            input: Optimistic::new(Duration::ZERO, SWITCH_TIMEOUT),
            seen: None,
            power: Optimistic::new(Duration::ZERO, POWER_TIMEOUT),
            mute: Optimistic::new(Duration::ZERO, SLIDER_SETTLE),
        }
    }
}

impl Global {
    pub(crate) fn view(&self, host: &Host) -> View {
        let v = host.volume().unwrap_or(Volume { level: 0, max: MAX_VOLUME, muted: false });
        let s: Option<Sources> = host.sources();
        let reported = s.as_ref().map(|s| s.current.clone()).unwrap_or_default();
        let chosen = host.chosen();
        View {
            volume: self.volume.resolve(v.level),
            volume_max: v.max,
            muted: self.mute.resolve(v.muted),
            switching: chosen.is_none() && self.input.pending(&reported),
            input: chosen.unwrap_or_else(|| self.input.resolve(reported)),
            // The device is the source of truth: anything short of on is off. With no power binding there is nothing to
            // switch off.
            on: self.power.resolve(host.power().is_none_or(|p| p.on)),
        }
    }

    /// Whether the device has moved to another input since it was last asked, as when someone uses its own remote.
    /// The first report is only noted.
    pub(crate) fn device_moved(&mut self, host: &Host) -> bool {
        let Some(now) = host.sources().map(|s| s.current) else { return false };
        self.seen.replace(now.clone()).is_some_and(|before| before != now)
    }

    pub(crate) fn select_input(&mut self, host: &Host, id: String) {
        self.input.ask(id.clone());
        host.send_source(SourceIntent::Select(id));
    }

    /// Switch on if off, off if on.
    pub(crate) fn toggle_power(&mut self, host: &Host, on: bool) {
        self.power.ask(!on);
        host.send_power(PowerIntent::Set(!on));
    }

    /// A slider step to `level`; the slider's pacing decides when it is sent.
    pub(crate) fn slide_to(&mut self, level: i32) {
        self.volume.ask(level);
    }

    /// Follows what this remote last asked for, since the device reports late.
    pub(crate) fn toggle_mute(&mut self, host: &Host, muted: bool) {
        self.mute.ask(!muted);
        host.send_volume(VolumeIntent::Mute(!muted));
    }
}

/// Why there is nothing to pick from, if there is not.
/// The mark an input has when the user gave it none: that of the driver in its slots, or else one found from what
/// the device calls it, or from the name the user gave it.
pub(crate) fn own_mark(host: &Host, input: &Input) -> &'static str {
    let guessed = || [&input.id, &input.name].into_iter().map(|n| marks::guess(n)).find(|m| *m != marks::GENERIC).unwrap_or(marks::GENERIC);
    host.icon(input).unwrap_or_else(|| guessed().path)
}

/// An input as the screen shows it: with the mark and colour the user gave it, or else the mark of the driver in its
/// slots, or else one found from its name.
pub(crate) fn entry(host: &Host, input: Input) -> InputEntry {
    let icon = input.icon.as_deref().and_then(marks::by_id).map_or_else(|| own_mark(host, &input), |m| m.path);
    let colour = input.colour.as_deref().and_then(swatch::by_id);
    InputEntry { id: input.id, name: input.name, icon, colour }
}

pub(crate) fn no_inputs(host: &Host, links_down: bool) -> NoInputs {
    let all = host.inputs();
    match host.modules().global.source.as_ref() {
        _ if all.iter().any(|i| !i.hidden) => NoInputs::No,
        _ if !all.is_empty() => NoInputs::Hidden,
        Some(b) => NoInputs::Source(source(host, links_down, &b.driver)),
        None => NoInputs::Nothing,
    }
}

/// Whether `role` can be used. `links_down` is the demo's every-driver-down toggle.
pub(crate) fn reach_of(host: &Host, links_down: bool, role: Role) -> Reach {
    reach(host.modules().binding(role).map(|b| source(host, links_down, &b.driver)), host.bound(role))
}

pub(crate) fn ready(host: &Host, links_down: bool, role: Role) -> bool {
    reach_of(host, links_down, role) == Reach::Ready
}

/// `bound` is what the role is bound to, if anything; `port` that its driver gave it a port. Only a driver that cannot
/// work (down, or not set up or paired) stops a bound role: one still connecting is let through, as it may be up any
/// moment and its port takes what is sent.
pub(crate) fn reach(bound: Option<Source>, port: bool) -> Reach {
    let Some(source) = bound else { return Reach::NotSetUp };
    match source.status.health {
        Health::Down | Health::NotSetUp | Health::NotPaired => Reach::Source(source),
        Health::Up | Health::Connecting if port => Reach::Ready,
        Health::Up | Health::Connecting => Reach::NotSetUp,
    }
}

/// The driver `id` as a notice names it; one that is not running is not set up.
pub(crate) fn source(host: &Host, links_down: bool, id: &str) -> Source {
    let running = host.statuses().into_iter().find(|(d, ..)| d == id);
    Source {
        name: running.as_ref().map_or_else(|| id.to_string(), |(_, name, _)| name.clone()),
        icon: host.modules().drivers.get(id).and_then(|d| host.registry().spec(&d.kind)).map_or("", |s| s.icon),
        address: host.address(id),
        status: match running {
            None => Status::new(Health::NotSetUp),
            Some(_) if links_down => Status::new(Health::Down),
            Some((.., status)) => status,
        },
    }
}

/// Full scale when the volume has no limit of its own.
pub(crate) const MAX_VOLUME: i32 = 100;
/// The strip is 100 steps from silence to the volume limit; never less than one level a step.
pub(crate) fn slide(from: i32, steps: i32, max: i32) -> i32 {
    let by = (steps as f64 * max as f64 / 100.0).round() as i32;
    let by = if by == 0 { steps.signum() } else { by };
    (from + by).clamp(0, max)
}
pub(crate) fn volume_percent(volume: i32, max: i32) -> i32 {
    ((volume.max(0) as f64 / max.max(1) as f64) * 100.0).round().min(100.0) as i32
}
/// Receivers that report volume as dB + 80 (Denon, Marantz): their own dB reading is the level minus 80.
pub(crate) fn volume_db(volume: i32) -> String {
    match volume - 80 {
        db if db < 0 => format!("−{} dB", -db),
        0 => "0 dB".to_string(),
        db => format!("+{db} dB"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_scale() {
        assert_eq!(volume_db(62), "−18 dB");
        assert_eq!(volume_db(80), "0 dB");
        assert_eq!(volume_percent(72, 72), 100);
        assert_eq!(volume_percent(36, 72), 50);
        assert_eq!(volume_percent(80, 72), 100);
        assert_eq!(slide(0, 100, 72), 72);
        assert_eq!(slide(36, 1, 72), 37);
        assert_eq!(slide(36, -50, 72), 0);
    }

    fn bound(health: Health) -> Option<Source> {
        Some(Source { name: "Home Assistant".into(), icon: "", address: None, status: Status::new(health) })
    }

    #[test]
    fn a_role_is_ready_only_when_bound_to_a_driver_that_can_work() {
        assert_eq!(reach(None, false), Reach::NotSetUp, "nothing bound");
        assert_eq!(reach(bound(Health::Up), true), Reach::Ready);
        assert_eq!(reach(bound(Health::Connecting), true), Reach::Ready, "connecting is not called broken");
        assert_eq!(reach(bound(Health::Up), false), Reach::NotSetUp, "a driver that gives the role no port");
    }

    #[tokio::test]
    async fn each_role_is_read_from_its_binding_and_its_drivers_status() {
        use crate::host::testing::{Fakes, FAKE_GLOBAL};
        use crate::host::{Binding, Modules};
        let fakes = Fakes::default();
        let mut m = Modules::default();
        m.add_driver(FAKE_GLOBAL.id, Default::default());
        m.bind(Role::Volume, Some(Binding { driver: FAKE_GLOBAL.id.into(), target: "receiver".into() }));
        let host = Host::new(fakes.registry(), m);
        let fake = fakes.get(FAKE_GLOBAL.id);
        fake.set_status(Status::new(Health::Up));
        assert_eq!(reach_of(&host, false, Role::Volume), Reach::Ready);
        assert_eq!(reach_of(&host, false, Role::Power), Reach::NotSetUp, "no power, and no source for it to follow");
        assert_eq!(reach_of(&host, false, Role::Voice), Reach::NotSetUp);
        assert!(matches!(reach_of(&host, true, Role::Volume), Reach::Source(s) if s.status.health == Health::Down), "every driver down");
        fake.set_status(Status::new(Health::Down));
        assert!(matches!(reach_of(&host, false, Role::Volume), Reach::Source(s) if s.name == FAKE_GLOBAL.name && s.status.health == Health::Down));
        assert_eq!(reach_of(&host, false, Role::Voice), Reach::NotSetUp, "unbound stays not set up while the driver is down");
    }

    #[tokio::test]
    async fn an_empty_list_says_why_and_the_device_moving_is_noticed() {
        use crate::host::testing::{Fakes, FAKE_GLOBAL};
        use crate::host::{Binding, Modules};
        let fakes = Fakes::default();
        let mut m = Modules::default();
        m.add_driver(FAKE_GLOBAL.id, Default::default());
        let mut host = Host::new(fakes.registry(), m.clone());
        assert_eq!(no_inputs(&host, false), NoInputs::Nothing);
        let id = m.add_input("Shield", None, None).unwrap();
        m.set_hidden(&id, true);
        host.apply(m.clone());
        assert_eq!(no_inputs(&host, false), NoInputs::Hidden);
        m.set_hidden(&id, false);
        host.apply(m.clone());
        assert_eq!(no_inputs(&host, false), NoInputs::No);

        m.remove_input(&id);
        m.bind(Role::Source, Some(Binding { driver: FAKE_GLOBAL.id.into(), target: "receiver".into() }));
        host.apply(m);
        assert!(matches!(no_inputs(&host, false), NoInputs::Source(s) if s.name == FAKE_GLOBAL.name), "the device has listed none: it is named");

        let mut global = Global::default();
        let set = |current: &str| fakes.get(FAKE_GLOBAL.id).set_sources(Sources { current: current.into(), list: vec!["A".into(), "B".into()] });
        assert!(!global.device_moved(&host), "nothing reported yet");
        set("A");
        assert!(!global.device_moved(&host), "the first report is only noted");
        assert!(!global.device_moved(&host));
        set("B");
        assert!(global.device_moved(&host));
        assert!(!global.device_moved(&host));
    }

    #[test]
    fn an_unreachable_driver_is_not_called_not_set_up() {
        assert_eq!(reach(bound(Health::Down), true), Reach::Source(bound(Health::Down).unwrap()));
        for unfinished in [Health::NotSetUp, Health::NotPaired] {
            assert_eq!(reach(bound(unfinished), true), Reach::Source(bound(unfinished).unwrap()));
        }
    }
}
