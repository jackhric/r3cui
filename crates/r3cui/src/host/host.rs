//! Runs the drivers `modules.json` sets up and routes between them and the frontend: global control to its
//! bindings, keys and the stage to the current input's slots. The frontend sees ports and inputs, never a driver.

use r3cui_sdk::api::{Activate, Driver, KeyLight, Power, PowerIntent, PowerPort, RemoteKey, SourceIntent, SourcePort, Sources, Stage, Status, UiIntent, Voice, VoiceIntent, VoicePort, Volume, VolumeIntent, VolumePort};
use crate::host::config::{Binding, DriverEntry, Modules, Role};
use crate::host::inputs::{self, Input};
use crate::host::registry::Registry;
use crate::input::Button;
use crate::marks;
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::watch;
use tokio::task::JoinHandle;

struct Running {
    entry: DriverEntry,
    driver: Arc<dyn Driver>,
    /// Which start this is, so a port from before a restart is known to be stale.
    start: u64,
}

/// A global control port, with what it was bound to.
struct Bound<P> {
    port: P,
    start: u64,
    target: String,
}

/// A key given an action, as the screen shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyHold {
    pub key: Button,
    pub name: String,
    pub mark: &'static str,
}

pub struct Host {
    registry: Registry,
    modules: Modules,
    running: BTreeMap<String, Running>,
    volume: Option<Bound<VolumePort>>,
    source: Option<Bound<SourcePort>>,
    power: Option<Bound<PowerPort>>,
    voice: Option<Bound<VoicePort>>,
    key_light: Option<watch::Receiver<Option<KeyLight>>>,
    /// Bumped whenever anything a driver shows changes.
    changed: watch::Sender<u64>,
    forwarders: Vec<JoinHandle<()>>,
    starts: u64,
    /// The UI slot told it is on screen, and whether it was told the remote is awake.
    shown: Option<(String, bool)>,
}

impl Host {
    /// Must be called within a tokio runtime: drivers start their tasks here.
    pub fn new(registry: Registry, modules: Modules) -> Self {
        let mut host = Self {
            registry,
            modules: Modules::default(),
            running: BTreeMap::new(),
            volume: None,
            source: None,
            power: None,
            voice: None,
            key_light: None,
            changed: watch::channel(0).0,
            forwarders: Vec::new(),
            starts: 0,
            shown: None,
        };
        host.apply(modules);
        host
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn modules(&self) -> &Modules {
        &self.modules
    }

    /// Changes to the setup: drivers whose settings changed restart, removed ones stop, and every binding is made
    /// again.
    pub fn apply(&mut self, modules: Modules) {
        self.running.retain(|id, r| modules.drivers.get(id) == Some(&r.entry));
        for (id, entry) in &modules.drivers {
            if self.running.contains_key(id) {
                continue;
            }
            match self.registry.start(entry) {
                Some(driver) => {
                    tracing::info!("driver {id} ({}) started", entry.kind);
                    self.starts += 1;
                    self.running.insert(id.clone(), Running { entry: entry.clone(), driver, start: self.starts });
                }
                None => tracing::warn!("driver {id}: no driver type {:?}", entry.kind),
            }
        }
        if self.shown.as_ref().is_some_and(|(id, _)| !self.running.contains_key(id)) {
            self.shown = None;
        }
        self.modules = modules;
        self.bind();
    }

    fn bind(&mut self) {
        for f in self.forwarders.drain(..) {
            f.abort();
        }
        // A binding that hasn't changed keeps its port: a new one starts empty until the driver fills it, and the
        // inputs would blink out meanwhile.
        self.volume = rebind(self.volume.take(), &self.modules.global.volume, &self.running, |d, t| d.volume(t));
        self.source = rebind(self.source.take(), &self.modules.global.source, &self.running, |d, t| d.source(t));
        self.power = rebind(self.power.take(), &self.modules.power_binding().cloned(), &self.running, |d, t| d.power(t));
        self.voice = rebind(self.voice.take(), &self.modules.global.voice, &self.running, |d, t| d.voice(t));
        self.key_light = self.running.values().find_map(|r| r.driver.key_light());

        let changed = self.changed.clone();
        let mut watch_all = Vec::new();
        if let Some(b) = &self.volume {
            watch_all.push(forward(b.port.view.clone(), changed.clone()));
        }
        if let Some(b) = &self.source {
            watch_all.push(forward(b.port.view.clone(), changed.clone()));
        }
        if let Some(b) = &self.power {
            watch_all.push(forward(b.port.view.clone(), changed.clone()));
        }
        if let Some(b) = &self.voice {
            watch_all.push(forward(b.port.view.clone(), changed.clone()));
        }
        if let Some(k) = &self.key_light {
            watch_all.push(forward(k.clone(), changed.clone()));
        }
        for r in self.running.values() {
            watch_all.push(forward(r.driver.status(), changed.clone()));
            if let Some(ui) = r.driver.ui() {
                watch_all.push(forward(ui.view, changed.clone()));
            }
        }
        self.forwarders = watch_all;
        self.changed.send_modify(|n| *n += 1);
    }

    /// Fires whenever there is something new to show.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    pub fn driver(&self, id: &str) -> Option<Arc<dyn Driver>> {
        self.running.get(id).map(|r| r.driver.clone())
    }

    pub fn volume(&self) -> Option<Volume> {
        self.volume.as_ref().and_then(|b| b.port.get())
    }

    pub fn has_volume(&self) -> bool {
        self.volume.is_some()
    }

    pub fn send_volume(&self, intent: VolumeIntent) -> bool {
        self.volume.as_ref().map(|b| b.port.send(intent)).is_some()
    }

    pub fn sources(&self) -> Option<Sources> {
        self.source.as_ref().and_then(|b| b.port.get())
    }

    pub fn send_source(&self, intent: SourceIntent) -> bool {
        self.source.as_ref().map(|b| b.port.send(intent)).is_some()
    }

    pub fn power(&self) -> Option<Power> {
        self.power.as_ref().and_then(|b| b.port.get())
    }

    pub fn send_power(&self, intent: PowerIntent) -> bool {
        self.power.as_ref().map(|b| b.port.send(intent)).is_some()
    }

    /// The driver `role` is bound to gave it a port.
    pub fn bound(&self, role: Role) -> bool {
        match role {
            Role::Volume => self.volume.is_some(),
            Role::Source => self.source.is_some(),
            Role::Power => self.power.is_some(),
            Role::Voice => self.voice.is_some(),
        }
    }

    /// Something is set up to take voice.
    pub fn has_voice(&self) -> bool {
        self.voice.is_some()
    }

    pub fn voice(&self) -> Option<Voice> {
        self.voice.as_ref().and_then(|b| b.port.get())
    }

    pub fn send_voice(&self, intent: VoiceIntent) -> bool {
        self.voice.as_ref().map(|b| b.port.send(intent)).is_some()
    }

    pub fn key_light(&self) -> Option<KeyLight> {
        self.key_light.as_ref().and_then(|k| *k.borrow())
    }

    /// Every input, hidden ones included: the Inputs device's, as far as it has listed them, and the hand-made ones.
    pub fn inputs(&self) -> Vec<Input> {
        let reported = self.sources().map(|s| s.list).unwrap_or_default();
        inputs::inputs(&reported, &self.modules)
    }

    /// The input r3cui is on by its own choice, by id: the hand-made one picked, or, with no Inputs device to follow,
    /// the first one shown. `None` means r3cui is on whatever the device has on.
    pub fn chosen(&self) -> Option<String> {
        let all = self.inputs();
        let picked = self.modules.current.as_ref().filter(|id| all.iter().any(|i| i.custom && i.id == **id));
        picked.cloned().or_else(|| all.iter().find(|i| !i.hidden).map(|i| i.id.clone()).filter(|_| self.source.is_none()))
    }

    /// The input whose slots are in use while the one with id `shown` is on (as the frontend shows it, which may be
    /// ahead of what the source has reported).
    pub fn current(&self, shown: &str) -> Option<Input> {
        let all = self.inputs();
        inputs::current(&all, shown).cloned()
    }

    fn ui_of(&self, input: Option<&Input>) -> Option<r3cui_sdk::api::UiPort> {
        self.running.get(input?.ui.as_deref()?)?.driver.ui()
    }

    pub fn stage(&self, input: Option<&Input>) -> Stage {
        self.ui_of(input).map(|p| p.get()).unwrap_or_default()
    }

    /// `false` when the input has nothing in its remote slot.
    pub fn key(&self, input: Option<&Input>, key: RemoteKey) -> bool {
        let remote = input.and_then(|i| self.running.get(i.remote.as_deref()?)?.driver.remote());
        remote.is_some_and(|r| r.send(key).is_ok())
    }

    pub fn send_ui(&self, input: Option<&Input>, intent: UiIntent) -> bool {
        self.ui_of(input).map(|p| p.send(intent)).is_some()
    }

    /// Tells UI drivers whether they are on screen, as that changes.
    pub fn show(&mut self, input: Option<&Input>, awake: bool) {
        let now = input.and_then(|i| i.ui.clone()).filter(|id| self.running.contains_key(id)).map(|id| (id, awake));
        if now == self.shown {
            return;
        }
        if let Some((old, _)) = self.shown.take() {
            if now.as_ref().is_none_or(|(id, _)| *id != old) {
                if let Some(p) = self.running.get(&old).and_then(|r| r.driver.ui()) {
                    p.send(UiIntent::Shown(false));
                }
            }
        }
        if let Some((id, awake)) = &now {
            if let Some(p) = self.running.get(id).and_then(|r| r.driver.ui()) {
                p.send(UiIntent::Shown(*awake));
            }
        }
        self.shown = now;
    }

    /// One row per driver set up: its instance id, its name and how it is.
    pub fn statuses(&self) -> Vec<(String, String, Status)> {
        self.running.iter().map(|(id, r)| (id.clone(), r.driver.spec().name.to_string(), r.driver.status().borrow().clone())).collect()
    }

    /// Where the driver `id` reaches its device, as set up.
    pub fn address(&self, id: &str) -> Option<String> {
        let entry = self.modules.drivers.get(id)?;
        entry.text(self.registry.spec(&entry.kind)?.address?)
    }

    /// The mark of the driver that fills `input`'s screen slot, or else its remote slot.
    pub fn icon(&self, input: &Input) -> Option<&'static str> {
        let mark = |slot: &Option<String>| Some(self.running.get(slot.as_deref()?)?.driver.mark(&input.id)).filter(|i| !i.is_empty());
        mark(&input.ui).or_else(|| mark(&input.remote))
    }

    /// The keys that run something when held, with the mark each wears (a generic one when it was removed).
    pub fn holds(&self) -> Vec<KeyHold> {
        let mark = |id: &str| marks::by_id(id).unwrap_or(marks::GENERIC).path;
        self.modules.global.holds.iter().map(|(key, h)| KeyHold { key: *key, name: h.name.clone(), mark: mark(&h.mark) }).collect()
    }

    /// Runs what holding `button` is set to. `false` when it has no action, or its driver is gone or gives no port.
    pub fn run_hold(&self, button: Button) -> bool {
        let Some(hold) = self.modules.global.holds.get(&button) else { return false };
        let Binding { driver, target } = &hold.binding;
        let Some(port) = self.running.get(driver).and_then(|r| r.driver.activate(target)) else {
            tracing::warn!("{button:?} held: {driver} cannot run {target}");
            return false;
        };
        port.send(Activate).is_ok()
    }

    /// Whether global control or `input` relies on the driver `id`.
    pub fn in_use(&self, id: &str, input: Option<&Input>) -> bool {
        let g = &self.modules.global;
        let bound = [&g.volume, &g.source, &g.voice].into_iter().flatten().chain(self.modules.power_binding()).any(|b| b.driver == id);
        bound || input.is_some_and(|i| i.remote.as_deref() == Some(id) || i.ui.as_deref() == Some(id))
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        for f in self.forwarders.drain(..) {
            f.abort();
        }
    }
}

fn rebind<P>(old: Option<Bound<P>>, binding: &Option<Binding>, running: &BTreeMap<String, Running>, make: impl Fn(&dyn Driver, &str) -> Option<P>) -> Option<Bound<P>> {
    let b = binding.as_ref()?;
    let r = running.get(&b.driver)?;
    if let Some(old) = old.filter(|o| o.start == r.start && o.target == b.target) {
        return Some(old);
    }
    Some(Bound { port: make(r.driver.as_ref(), &b.target)?, start: r.start, target: b.target.clone() })
}

fn forward<T: Send + Sync + 'static>(mut rx: watch::Receiver<T>, changed: watch::Sender<u64>) -> JoinHandle<()> {
    tokio::spawn(async move {
        while rx.changed().await.is_ok() {
            changed.send_modify(|n| *n += 1);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use r3cui_sdk::api::{Health, Media};
    use crate::host::config::{HoldAction, Role, Slot};
    use crate::host::testing::{FakeDriver, Fakes, FAKE_GLOBAL, FAKE_HOST, FAKE_PLAYER};
    use std::time::{Duration, Instant};

    fn setup() -> (Host, Fakes) {
        let fakes = Fakes::default();
        let mut m = Modules::default();
        m.add_driver(FAKE_GLOBAL.id, Default::default());
        m.add_driver(FAKE_PLAYER.id, Default::default());
        m.bind(Role::Volume, Some(Binding { driver: FAKE_GLOBAL.id.into(), target: "receiver".into() }));
        m.bind(Role::Source, Some(Binding { driver: FAKE_GLOBAL.id.into(), target: "receiver".into() }));
        m.bind(Role::Power, Some(Binding { driver: FAKE_GLOBAL.id.into(), target: "switch".into() }));
        m.set_slot("KODI", Slot::Remote, Some(FAKE_PLAYER.id.into()));
        m.set_slot("KODI", Slot::Ui, Some(FAKE_PLAYER.id.into()));
        (Host::new(fakes.registry(), m), fakes)
    }

    fn report_sources(fake: &FakeDriver, current: &str) {
        fake.set_sources(Sources { current: current.into(), list: vec!["TV".into(), "KODI".into()] });
    }

    fn hold(target: &str, mark: &str) -> HoldAction {
        HoldAction { binding: Binding { driver: FAKE_PLAYER.id.into(), target: target.into() }, name: "Movie night".into(), mark: mark.into() }
    }

    #[tokio::test]
    async fn holding_a_key_runs_its_action_on_its_driver() {
        let (mut host, fakes) = setup();
        let player = fakes.get(FAKE_PLAYER.id);
        let mut m = host.modules().clone();
        assert!(m.set_hold(Button::Play, hold("script.movie_night", "tv")));
        host.apply(m);
        assert!(!host.run_hold(Button::Stop), "no action on it");
        assert!(host.run_hold(Button::Play));
        assert_eq!(player.activated(), ["script.movie_night"]);
        assert_eq!(player.keys(), [], "the hold is not also a tap");
    }

    #[tokio::test]
    async fn a_hold_whose_driver_is_gone_does_nothing() {
        let (mut host, fakes) = setup();
        let mut m = host.modules().clone();
        m.set_hold(Button::Play, HoldAction { binding: Binding { driver: "gone".into(), target: "script.x".into() }, ..hold("", "tv") });
        host.apply(m);
        assert!(!host.run_hold(Button::Play));
        assert_eq!(fakes.get(FAKE_PLAYER.id).activated(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn the_holds_are_listed_with_their_marks_and_a_removed_mark_is_generic() {
        let (mut host, _fakes) = setup();
        let mut m = host.modules().clone();
        m.set_hold(Button::Play, hold("script.a", "tv"));
        m.set_hold(Button::Record, hold("script.b", "no-such-mark"));
        host.apply(m);
        let holds = host.holds();
        assert_eq!(holds.iter().map(|h| h.key).collect::<Vec<_>>(), [Button::Play, Button::Record]);
        assert_eq!(holds[0].mark, marks::by_id("tv").unwrap().path);
        assert_eq!(holds[1].mark, marks::GENERIC.path);
    }

    #[tokio::test]
    async fn a_drivers_address_is_its_address_field() {
        let (mut host, _fakes) = setup();
        assert_eq!(host.address(FAKE_PLAYER.id), None, "not filled in");
        assert_eq!(host.address(FAKE_GLOBAL.id), None, "has no address field");
        let mut m = host.modules().clone();
        m.drivers.get_mut(FAKE_PLAYER.id).unwrap().fields.insert(FAKE_HOST.into(), "192.0.2.20".into());
        host.apply(m);
        assert_eq!(host.address(FAKE_PLAYER.id).as_deref(), Some("192.0.2.20"));
    }

    #[tokio::test]
    async fn keys_go_to_the_current_inputs_remote_slot() {
        let (host, fakes) = setup();
        let (global, player) = (fakes.get(FAKE_GLOBAL.id), fakes.get(FAKE_PLAYER.id));
        assert!(host.inputs().is_empty(), "the source hasn't reported yet");
        report_sources(&global, "KODI");
        let kodi = host.current("KODI");
        assert!(host.key(kodi.as_ref(), RemoteKey::Up));
        assert!(!host.key(host.current("TV").as_ref(), RemoteKey::Down), "TV has no remote slot");
        tokio::task::yield_now().await;
        assert_eq!(player.keys(), [RemoteKey::Up]);
        assert!(global.keys().is_empty());
    }

    #[tokio::test]
    async fn volume_and_source_go_to_their_bindings() {
        let (host, fakes) = setup();
        let global = fakes.get(FAKE_GLOBAL.id);
        global.set_volume(Volume { level: 40, max: 72, muted: false });
        assert_eq!(host.volume().map(|v| v.level), Some(40));
        assert!(host.send_volume(VolumeIntent::Up));
        assert!(host.send_source(SourceIntent::Select("TV".into())));
        tokio::task::yield_now().await;
        assert_eq!(global.volume_intents(), [VolumeIntent::Up]);
        assert_eq!(global.source_intents(), [SourceIntent::Select("TV".into())]);
        assert_eq!(global.targets_bound(), ["receiver", "receiver", "switch"]);
        global.set_power(Power { on: true });
        assert_eq!(host.power(), Some(Power { on: true }));
        assert!(host.send_power(PowerIntent::Set(false)));
        tokio::task::yield_now().await;
        assert_eq!(global.power_intents(), [PowerIntent::Set(false)]);
    }

    #[tokio::test]
    async fn the_stage_follows_the_input_and_ui_drivers_hear_when_shown() {
        let (mut host, fakes) = setup();
        let (global, player) = (fakes.get(FAKE_GLOBAL.id), fakes.get(FAKE_PLAYER.id));
        report_sources(&global, "KODI");
        let media = Media {
            title: "2001".into(),
            subtitle: String::new(),
            paused: false,
            position: Duration::ZERO,
            measured_at: Instant::now(),
            total: Duration::from_secs(9000),
            format: String::new(),
            poster: String::new(),
            backdrop: String::new(),
            audio: vec![],
            audio_current: None,
            subtitles: vec![],
            subtitle_current: None,
        };
        player.set_stage(Stage { media: Some(media), ..Stage::default() });
        let kodi = host.current("KODI");
        assert_eq!(host.stage(kodi.as_ref()).media.unwrap().title, "2001");
        assert_eq!(host.stage(host.current("TV").as_ref()), Stage::default(), "an empty slot is a blank stage");
        host.show(kodi.as_ref(), true);
        host.show(kodi.as_ref(), true);
        host.show(host.current("TV").as_ref(), true);
        tokio::task::yield_now().await;
        assert_eq!(player.ui_intents(), [UiIntent::Shown(true), UiIntent::Shown(false)]);
    }

    #[tokio::test]
    async fn changes_wake_the_frontend() {
        let (host, fakes) = setup();
        let mut changes = host.changes();
        changes.borrow_and_update();
        fakes.get(FAKE_PLAYER.id).set_status(Status::new(Health::Up));
        tokio::time::timeout(Duration::from_secs(1), changes.changed()).await.unwrap().unwrap();
        assert_eq!(host.statuses().iter().map(|(id, _, s)| (id.as_str(), s.health)).collect::<Vec<_>>(), [(FAKE_GLOBAL.id, Health::Connecting), (FAKE_PLAYER.id, Health::Up)]);
        assert!(host.in_use(FAKE_GLOBAL.id, None));
        report_sources(&fakes.get(FAKE_GLOBAL.id), "KODI");
        assert!(host.in_use(FAKE_PLAYER.id, host.current("KODI").as_ref()) && !host.in_use(FAKE_PLAYER.id, None));
    }

    #[tokio::test]
    async fn without_a_source_only_what_is_made_by_hand_is_an_input() {
        let fakes = Fakes::default();
        let mut m = Modules::default();
        m.add_driver(FAKE_PLAYER.id, Default::default());
        let mut host = Host::new(fakes.registry(), m.clone());
        assert!(host.inputs().is_empty() && host.chosen().is_none());
        assert!(!host.key(host.current("").as_ref(), RemoteKey::Select), "nothing to send keys to");
        assert_eq!(host.volume(), None);
        assert!(!host.send_volume(VolumeIntent::Up));

        let id = m.add_input("Shield", Some(FAKE_PLAYER.id.into()), None).unwrap();
        host.apply(m);
        assert_eq!(host.chosen().as_deref(), Some(id.as_str()), "the first one shown is on");
        assert!(host.key(host.current(&id).as_ref(), RemoteKey::Select));
    }

    #[tokio::test]
    async fn a_picked_hand_made_input_is_on_beside_the_sources_and_goes_when_deleted() {
        let (mut host, fakes) = setup();
        report_sources(&fakes.get(FAKE_GLOBAL.id), "TV");
        let mut m = host.modules().clone();
        let id = m.add_input("Shield", Some(FAKE_PLAYER.id.into()), None).unwrap();
        host.apply(m.clone());
        assert_eq!(host.inputs().iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["TV", "KODI", "Shield"]);
        assert_eq!(host.chosen(), None, "the device's current input stays on until one is picked here");

        m.current = Some(id.clone());
        host.apply(m.clone());
        assert_eq!(host.chosen().as_deref(), Some(id.as_str()));
        assert!(host.key(host.current(&id).as_ref(), RemoteKey::Up));
        tokio::task::yield_now().await;
        assert_eq!(fakes.get(FAKE_PLAYER.id).keys(), [RemoteKey::Up]);

        m.set_hidden("TV", true);
        host.apply(m.clone());
        assert_eq!(host.chosen().as_deref(), Some(id.as_str()), "hiding another changes nothing");
        m.remove_input(&id);
        host.apply(m);
        assert_eq!(host.chosen(), None);
        assert!(host.current(&id).is_none());
    }

    #[tokio::test]
    async fn other_changes_keep_global_control_bound() {
        let (mut host, fakes) = setup();
        report_sources(&fakes.get(FAKE_GLOBAL.id), "KODI");
        let mut m = host.modules().clone();
        m.set_hidden("TV", true);
        host.apply(m);
        assert_eq!(fakes.get(FAKE_GLOBAL.id).targets_bound().len(), 3, "not asked for new ports");
        assert_eq!(host.inputs().len(), 2, "the inputs never blink out");
    }

    #[tokio::test]
    async fn power_follows_the_source_until_it_has_its_own_binding() {
        let (mut host, fakes) = setup();
        let global = fakes.get(FAKE_GLOBAL.id);
        let mut m = host.modules().clone();
        m.bind(Role::Power, None);
        host.apply(m);
        assert_eq!(global.targets_bound(), ["receiver", "receiver", "switch", "receiver"], "rebound to the source's target");
        assert!(host.send_power(PowerIntent::Set(true)));
        let mut m = host.modules().clone();
        m.bind(Role::Source, None);
        host.apply(m);
        assert!(!host.send_power(PowerIntent::Set(true)), "nothing to switch");
        assert_eq!(host.power(), None);
    }

    #[tokio::test]
    async fn removing_a_driver_stops_it_and_unbinds() {
        let (mut host, fakes) = setup();
        let mut m = host.modules().clone();
        m.remove_driver(FAKE_GLOBAL.id);
        host.apply(m);
        assert!(!host.send_volume(VolumeIntent::Up));
        assert_eq!(fakes.started(FAKE_PLAYER.id), 1, "an unchanged driver keeps running");
        let mut m = host.modules().clone();
        m.set_field(FAKE_PLAYER.id, FAKE_PLAYER.field(FAKE_HOST).unwrap(), "elsewhere");
        host.apply(m);
        assert_eq!(fakes.started(FAKE_PLAYER.id), 2, "a changed one restarts");
    }
}
