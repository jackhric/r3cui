//! The live session: the core connection for the remote's own state (power, battery, Wi-Fi, display, the key
//! backlight), the drivers for everything else, and the event loop that joins them to the screen. The frontend
//! talks to the host's ports and inputs; it never names a driver.

use crate::i18n;
use crate::Configurator;
use crate::Playback;
use crate::Cfg;
use slint::ComponentHandle;
use crate::Kb;
use crate::AppWindow;
use crate::app::global::{self, slide, Global};
use crate::app::integrations::{Effect, Integrations};
use crate::app::model::{InputEntry, Model};
use crate::app::software::{self, Software};
use crate::app::voice::{self as voice_key, VoiceKey};
use crate::app::webconfig;
use crate::app::{Later, Settings, UiAction, settings};
use crate::art::{backdrop_pixels, fetch_image, poster_pixels, vibrant};
use crate::hardware::feedback;
use crate::input::{slider, Route, VolumeKey};
use crate::remote::health;
use crate::remote::system::{load_settings, System};
use crate::remote::link::Link;
use crate::remote::wifi::{Outcome, Request, Wifi};
use crate::view::library::Wall;
use crate::view::screen::Screen;
use crate::{Menu, MenuItem, PageId, PowerAction};
use crate::{InputKind, KbPurpose, Picker};
use crate::view::software::show as show_software;
use crate::view::{finish_join, flash_volume, render, set_poster_accent, set_status, show_settings, show_tracks, ui};
use crate::coreapi::{CoreEvent, SystemCommand};
use r3cui_sdk::api::{Health, Media, PairError, Pairer, Stage, Status, UiIntent, VolumeIntent};
use crate::host::{Host, Input, KnownTargets, Modules, Role, Store};

use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

pub(crate) const RECONNECT_DELAY: Duration = Duration::from_secs(2);
const CLOCK_TICK: Duration = Duration::from_secs(1);
const DEFAULT_VOLUME_GAP_MS: u64 = 250;
const VOLUME_MAX_WAIT: Duration = Duration::from_millis(600);
const WIFI_REFRESH_AFTER_JOIN: Duration = Duration::from_millis(500);
const WIFI_REFRESH_AFTER_BAND_SWITCH: Duration = Duration::from_secs(10);
const WIFI_REFRESH_AFTER_SCAN: Duration = Duration::from_secs(6);
const WIFI_REFRESH_AFTER_ACTION: Duration = Duration::from_millis(800);
const KEYS_REPAINT_AFTER_WAKE: Duration = Duration::from_millis(400);

/// What outlives a core reconnect: the drivers and what the screen keeps of them.
pub(crate) struct Frontend {
    pub(crate) host: Host,
    /// Where the Integrations pages save; the demo keeps its setup to itself.
    store: Option<Store>,
    global: Global,
    wall: Wall,
    settings: Integrations,
    /// The pairing under way, between the device showing its code and the code being checked.
    pairer: Option<Box<dyn Pairer>>,
    /// The artwork on show, so it is fetched once per item.
    poster_url: String,
    /// r3cui's and the firmware's updates, and the web configurator.
    software: Software,
}

impl Frontend {
    /// The saved setup, or a first one from the old settings, or none. Within a tokio runtime.
    pub(crate) fn start(weak: slint::Weak<AppWindow>) -> Self {
        let store = store();
        let modules = first_modules(&store);
        tracing::info!(drivers = ?modules.drivers.keys().collect::<Vec<_>>(), "modules from {}", store.path.display());
        let known = KnownTargets::load(&store.known_path());
        Self { host: Host::new(crate::app::registry::registry(), modules), store: Some(store), global: Global::default(), wall: Wall::new(weak), settings: Integrations::with_known(known), pairer: None, poster_url: String::new(), software: Software::new(crate::remote::selfupdate::current_version(), move || software::kept_pin(&data_dir())) }
    }

    /// Back to a first run after the data folder was wiped: the drivers are stopped and set up again as a first launch
    /// would, and what they last offered is forgotten. Within a tokio runtime.
    pub(crate) fn reset(&mut self) {
        let Some(store) = &self.store else { return };
        let modules = first_modules(store);
        self.settings = Integrations::with_known(KnownTargets::load(&store.known_path()));
        self.pairer = None;
        self.host.apply(modules);
    }

    /// The demo's drivers, set up in memory. Within a tokio runtime.
    #[cfg(feature = "demo")]
    pub(crate) fn demo(weak: slint::Weak<AppWindow>) -> Self {
        let modules = crate::app::demo::integration::modules();
        Self { host: Host::new(crate::app::registry::registry(), modules), store: None, global: Global::default(), wall: Wall::new(weak), settings: Integrations::default(), pairer: None, poster_url: String::new(), software: Software::new(crate::remote::selfupdate::current_version(), demo_pins()) }
    }

    /// A browser's request to the web configurator.
    fn web(&mut self, call: webconfig::Call) -> webconfig::Answer {
        use webconfig::{Answer, Call};
        match &call {
            Call::Driver(id) => return self.host.driver(id).map_or_else(|| Answer::Failed(format!("{id} is not running")), Answer::Driver),
            Call::Targets { driver, kind, targets } => {
                if self.settings.targets_loaded(driver, *kind, targets.clone()) {
                    self.save_known();
                }
                return Answer::Done;
            }
            _ => {}
        }
        match webconfig::change(&self.host, &call) {
            Some(Err(why)) => return Answer::Failed(why),
            Some(Ok(modules)) => self.apply(modules),
            None => {}
        }
        Answer::Config(Box::new(webconfig::config(&self.host, self.settings.known(), &crate::remote::selfupdate::current_version().to_string())))
    }

    fn save_known(&self) {
        if let Some(store) = &self.store {
            let path = store.known_path();
            if let Err(e) = self.settings.known().save(&path) {
                tracing::warn!("{}: {e}", path.display());
            }
        }
    }

    /// Changes from the Integrations pages: saved, then applied.
    pub(crate) fn apply(&mut self, modules: Modules) {
        if let Some(store) = &self.store {
            if let Err(e) = store.save(&modules) {
                tracing::error!("{}: {e}", store.path.display());
            }
        }
        self.host.apply(modules);
    }

    /// An input picked on the screen. A hand-made one is only remembered here; the device is told nothing. Any other
    /// goes to the device, and r3cui follows it again.
    fn select(&mut self, id: String) {
        let own = self.host.inputs().iter().any(|i| i.custom && i.id == id);
        let mut modules = self.host.modules().clone();
        modules.current = own.then(|| id.clone());
        if modules != *self.host.modules() {
            self.apply(modules);
        }
        if !own {
            self.global.select_input(&self.host, id);
        }
    }

    /// The device went to another input by itself: r3cui goes with it, off a hand-made one.
    fn follow_device(&mut self) {
        if self.global.device_moved(&self.host) && self.host.modules().current.is_some() {
            let mut modules = self.host.modules().clone();
            modules.current = None;
            self.apply(modules);
        }
    }

    fn current(&self) -> Option<Input> {
        self.host.current(&self.global.view(&self.host).input)
    }

    fn stage(&self) -> Stage {
        self.host.stage(self.current().as_ref())
    }
}

/// The made-up core's PINs, in turn.
#[cfg(feature = "demo")]
fn demo_pins() -> impl FnMut() -> String + Send + 'static {
    let mut next = crate::app::demo::data::WEB_PINS.iter().cycle();
    move || next.next().map(|p| p.to_string()).unwrap_or_default()
}

/// `UC_DATA_HOME` on the remote (the only place it may write), seeded from the archive's `config/`; `./config` on
/// the desktop.
fn store() -> Store {
    let config = config_dir();
    match std::env::var_os("UC_DATA_HOME") {
        Some(data) => Store::new(std::path::Path::new(&data), Some(&config)),
        None => Store::new(&config, None),
    }
}

/// The saved setup, or a first one from the old settings, or none.
fn first_modules(store: &Store) -> Modules {
    match store.load() {
        Ok(Some(m)) => m,
        Ok(None) => {
            let first = settings::get().legacy_modules().unwrap_or_default();
            if first != Modules::default() {
                let _ = store.save(&first).map_err(|e| tracing::warn!("{}: {e}", store.path.display()));
            }
            first
        }
        Err(e) => {
            tracing::error!("{e}: starting with no drivers");
            Modules::default()
        }
    }
}

fn config_dir() -> std::path::PathBuf {
    std::env::var_os("UC_CONFIG_HOME").map_or_else(|| "config".into(), std::path::PathBuf::from)
}

/// Where r3cui may write what it keeps: `UC_DATA_HOME` on the remote, `./config` on the desktop.
pub(crate) fn data_dir() -> std::path::PathBuf {
    std::env::var_os("UC_DATA_HOME").map_or_else(config_dir, std::path::PathBuf::from)
}

/// Removes something kept there; it not being there is fine.
pub(crate) fn forget(path: &std::path::Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

struct Session<'a> {
    front: &'a mut Frontend,
    system: System,
    wifi: Wifi,
    voice: VoiceKey,
    /// r3cui's bridge integration, to tell how a voice session ended; none in the demo.
    bridge: Option<r3cui_bridge::link::LinkHandle>,
    /// Demo only: pretend every driver is unreachable.
    links_down: bool,
}

/// The microphone is live for `session`: the haptic cue to talk, and the aurora blooms.
fn live(session: u32) {
    feedback::play(feedback::VOICE_LIVE);
    crate::view::voice::live(session);
}

impl Session<'_> {
    /// A join is over: a failed one takes its saved network away. Whether this ended a join in progress.
    fn end_join(&mut self, link: &Link, weak: &slint::Weak<AppWindow>, outcome: Outcome) -> bool {
        let Some(attempt) = self.wifi.end_join() else { return false };
        if outcome != Outcome::Joined {
            link.forget(&attempt);
        }
        finish_join(weak, outcome);
        true
    }

    async fn join(&mut self, link: &Link, request: Request, later: &mpsc::UnboundedSender<Later>) {
        if !link.join(&mut self.wifi, request, later).await {
            let _ = later.send(Later::Joined(Outcome::Failed));
        }
    }

    /// Put everything on screen, and tell the UI slot whether it is showing.
    fn show(&mut self, weak: &slint::Weak<AppWindow>) {
        let current = self.front.current();
        let stage = self.front.host.stage(current.as_ref());
        for todo in self.voice.answered(self.front.host.voice().as_ref()) {
            if let (voice_key::Do::Report(msg), Some(bridge)) = (todo, &self.bridge) {
                bridge.send(msg);
            }
        }
        let m = self.model(current.as_ref(), &stage);
        self.front.host.show(current.as_ref(), m.awake && m.power_on);
        self.front.wall.show(stage.library.as_ref());
        self.sync_poster(weak, stage.media.as_ref());
        show_settings(weak, self.front.settings.page(&self.front.host));
        show_software(weak, self.front.software.view(Instant::now(), self.system.battery));
        crate::view::language::show(weak);
        crate::view::clock::show(weak);
        crate::remote::power_saving::show(weak, self.system.power_saving);
        render(weak, &m);
    }

    fn voice_do(&mut self, link: &Link, later: &mpsc::UnboundedSender<Later>, todo: Vec<voice_key::Do>) {
        for d in todo {
            match d {
                voice_key::Do::Driver(intent) => {
                    match &intent {
                        r3cui_sdk::api::VoiceIntent::Audio { pcm, .. } => crate::app::meter::hear(crate::app::meter::measure(pcm, voice_key::SAMPLE_RATE)),
                        r3cui_sdk::api::VoiceIntent::Cancel { .. } => feedback::stop(),
                        _ => {}
                    }
                    self.front.host.send_voice(intent);
                }
                voice_key::Do::CoreStart(s) => {
                    let link = link.clone();
                    tokio::spawn(async move { link.voice_start(s).await });
                    // The demo has no microphone to wait for: its made-up voice starts at once.
                    if self.bridge.is_none() {
                        live(s);
                    }
                }
                voice_key::Do::Live(s) => live(s),
                voice_key::Do::CoreEnd(s) => {
                    let link = link.clone();
                    tokio::spawn(async move { link.voice_end(s).await });
                }
                voice_key::Do::StartAfter(s, wait) => {
                    feedback::play(feedback::VOICE_WARMING);
                    let later = later.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(wait).await;
                        let _ = later.send(Later::VoiceStartDue(s));
                    });
                }
                voice_key::Do::EndAfter(s, wait) => {
                    let later = later.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(wait).await;
                        let _ = later.send(Later::VoiceEndDue(s));
                    });
                }
                voice_key::Do::Report(msg) => {
                    if let Some(bridge) = &self.bridge {
                        bridge.send(msg);
                    }
                }
            }
        }
    }

    /// Settings → Integrations: what a pick or back leads to.
    fn settings(&mut self, weak: &slint::Weak<AppWindow>, action: Settings, later: &mpsc::UnboundedSender<Later>) {
        let front = &mut *self.front;
        let effect = match action {
            Settings::Open => {
                front.settings.open();
                front.pairer = None;
                Effect::Stay
            }
            Settings::OpenForInputs => {
                front.settings.open_for_inputs(&front.host);
                front.pairer = None;
                let focus = front.settings.page(&front.host).focus as i32;
                ui(weak, move |app| app.go_to(PageId::Integrations, focus));
                Effect::Stay
            }
            Settings::Pick(i) => front.settings.pick(i, &front.host),
            Settings::Back => front.settings.back(),
            Settings::Step(dir, places) => {
                front.settings.step(dir, &places);
                Effect::Stay
            }
            Settings::Jump(key, places) => {
                front.settings.jump(key, &places);
                Effect::Stay
            }
            Settings::Tap(key) => front.settings.tap_key(key, &front.host),
            Settings::Reset => front.settings.reset(&front.host),
            Settings::Text(text) => {
                let focus = front.settings.page(&front.host).focus as i32;
                ui(weak, move |app| app.go_to(PageId::Integrations, focus));
                front.settings.text_entered(&text, &front.host)
            }
        };
        self.run(weak, effect, later);
    }

    fn run(&mut self, weak: &slint::Weak<AppWindow>, effect: Effect, later: &mpsc::UnboundedSender<Later>) {
        let front = &mut *self.front;
        match effect {
            Effect::Stay => {}
            Effect::Apply(modules) => front.apply(modules),
            Effect::Load { driver, kind } => {
                front.settings.loading(&driver, kind);
                show_settings(weak, front.settings.page(&front.host));
                if let Some(d) = front.host.driver(&driver) {
                    let later = later.clone();
                    tokio::spawn(async move {
                        let targets = d.targets(kind).await;
                        let _ = later.send(Later::Targets { driver, kind, targets });
                    });
                }
            }
            Effect::Text { title, caption, text, kind } => {
                let focus = front.settings.page(&front.host).focus as i32;
                ui(weak, move |app| {
                    app.global::<Kb>().set_purpose(KbPurpose::Text);
                    app.global::<Kb>().set_kind(kind);
                    app.global::<Kb>().set_title(title.into());
                    app.global::<Kb>().set_caption(caption.into());
                    app.global::<Cfg>().set_focus(focus);
                    app.global::<Kb>().invoke_start(text.into());
                    app.go_to(PageId::Keyboard, 0);
                });
            }
            Effect::Code { title, caption, len } => {
                let focus = front.settings.page(&front.host).focus as i32;
                ui(weak, move |app| {
                    app.global::<Kb>().set_purpose(KbPurpose::Code);
                    app.global::<Kb>().set_kind(InputKind::Text);
                    app.global::<Kb>().set_title(title.into());
                    app.global::<Kb>().set_caption(caption.into());
                    app.global::<Kb>().set_min_len(len as i32);
                    app.global::<Cfg>().set_focus(focus);
                    app.global::<Kb>().invoke_start(Default::default());
                    app.go_to(PageId::Keyboard, 0);
                });
            }
            Effect::Pair { driver, apply } => {
                if let Some(modules) = apply {
                    front.apply(modules);
                }
                front.pairer = None;
                let start = front.host.driver(&driver).and_then(|d| d.pair());
                let later = later.clone();
                tokio::spawn(async move {
                    let started = match start {
                        Some(start) => start.await,
                        None => Err(PairError::Failed(i18n::tr("Set it up first").into())),
                    };
                    let _ = later.send(Later::PairStarted(started));
                });
            }
            Effect::Finish { code } => match front.pairer.take() {
                Some(mut pairer) => {
                    let later = later.clone();
                    tokio::spawn(async move {
                        let checked = pairer.finish(&code).await;
                        let _ = later.send(Later::PairChecked(checked, pairer));
                    });
                }
                None => {
                    let lost = front.settings.pair_checked(Err(PairError::Failed(i18n::tr("Pairing was interrupted").into())), &front.host);
                    self.run(weak, lost, later);
                }
            },
            Effect::Leave => ui(weak, |app| app.go_to(PageId::Menu, app.global::<Menu>().invoke_row(MenuItem::Integrations))),
            Effect::OpenConfigurator => ui(weak, |app| {
                app.global::<Configurator>().set_from_integrations(true);
                app.go_to(PageId::Configurator, 0);
            }),
        }
    }

    fn model(&self, current: Option<&Input>, stage: &Stage) -> Model {
        let host = &self.front.host;
        let g = self.front.global.view(host);
        let links: Vec<health::Link> = host
            .statuses()
            .into_iter()
            .map(|(id, name, status)| health::Link { in_use: host.in_use(&id, current), name, status: if self.links_down { Status::new(Health::Down) } else { status } })
            .collect();
        let warning = health::warning(&self.wifi.ssid, &links);
        let inputs: Vec<InputEntry> = host.inputs().into_iter().filter(|i| !i.hidden).map(|i| global::entry(host, i)).collect();
        let no_inputs = global::no_inputs(host, self.links_down);
        let reach = |role| global::reach_of(host, self.links_down, role);
        let now = Instant::now();
        let media = stage.media.as_ref();
        let (duration, position) = media.map_or((0.0, 0.0), |m| (m.total.as_secs_f64(), m.position_at(now).as_secs_f64()));
        Model {
            key_light: host.key_light().unwrap_or_default(),
            wifi_ssid: self.wifi.ssid.clone(),
            wifi: self.wifi.networks.clone(),
            wifi_saved: self.wifi.saved.clone(),
            wifi_link: self.wifi.link.clone(),
            wifi_band: self.wifi.band.clone(),
            scanning: self.wifi.scanning,
            warning,
            volume: g.volume,
            has_volume: host.has_volume(),
            volume_reach: reach(Role::Volume),
            power_reach: reach(Role::Power),
            voice_reach: reach(Role::Voice),
            volume_max: g.volume_max,
            muted: g.muted,
            inputs,
            no_inputs,
            has_voice: host.has_voice(),
            holds: host.holds(),
            voice: self.voice.shown(host.voice().as_ref()).cloned(),
            input: current.map_or(g.input, |i| i.id.clone()),
            switching: g.switching,
            staged: current.is_some_and(|i| i.ui.is_some()),
            title: media.map(|m| m.title.clone()).unwrap_or_default(),
            paused: media.is_none_or(|m| m.paused),
            duration,
            position,
            media_format: media.map(|m| m.format.clone()).unwrap_or_default(),
            media_sub: media.map(|m| m.subtitle.clone()).unwrap_or_default(),
            app: stage.app.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
            battery: self.system.battery,
            charging: self.system.charging,
            awake: self.system.awake,
            power_on: g.on,
        }
    }

    /// Fetch the artwork whenever what's playing changes: the poster, and behind it the item's backdrop (the poster
    /// again when it has none), blurred.
    fn sync_poster(&mut self, weak: &slint::Weak<AppWindow>, media: Option<&Media>) {
        let (url, fanart) = media.map(|m| (m.poster.clone(), m.backdrop.clone())).unwrap_or_default();
        if url == self.front.poster_url {
            return;
        }
        self.front.poster_url = url.clone();
        let weak = weak.clone();
        tokio::task::spawn_blocking(move || {
            let fetch = |u: &str| (!u.is_empty()).then(|| fetch_image(u).map_err(|e| tracing::warn!("artwork {}: {e:#}", crate::art::shown(u))).ok()).flatten();
            let (poster, fanart) = (fetch(&url), fetch(&fanart));
            let backdrop = fanart.as_ref().or(poster.as_ref()).map(backdrop_pixels);
            let tint = poster.as_ref().and_then(vibrant::accent);
            let poster = poster.as_ref().map(poster_pixels);
            ui(&weak, move |app| {
                set_poster_accent(&app, tint);
                app.global::<Playback>().set_poster(poster.map(slint::Image::from_rgba8).unwrap_or_default());
                app.global::<Playback>().set_backdrop(backdrop.map(slint::Image::from_rgba8).unwrap_or_default());
            });
        });
    }
}

/// The picker's rows (label, detail) and the one on now; subtitles start with Off.
fn tracks(media: Option<&Media>, picker: Picker) -> (Vec<(String, String)>, usize) {
    let Some(m) = media else { return (vec![], usize::MAX) };
    let rows = |list: &[r3cui_sdk::api::Track]| list.iter().map(|t| (t.label.clone(), t.detail.clone())).collect::<Vec<_>>();
    match picker {
        Picker::Audio => (rows(&m.audio), m.audio_current.unwrap_or(usize::MAX)),
        Picker::Subtitles => {
            let mut all = vec![(i18n::tr("Off").to_string(), String::new())];
            all.extend(rows(&m.subtitles));
            (all, m.subtitle_current.map_or(0, |i| i + 1))
        }
    }
}

pub(crate) async fn run(weak: &slint::Weak<AppWindow>, actions: &mut mpsc::UnboundedReceiver<UiAction>, front: &mut Frontend) -> anyhow::Result<()> {
    let cfg = crate::coreapi::Config::from_env()?;
    set_status(weak, false, i18n::trf("Connecting to {}…", &[&cfg.url]));
    let (core, events) = crate::coreapi::connect(cfg).await?;
    let (mut system, wifi) = tokio::join!(System::load(&core), Wifi::load(&core));
    system.power_saving = load_settings(weak, &core).await;
    if let Err(e) = core.announce_ui(&crate::remote::selfupdate::current_version().to_string()).await {
        tracing::warn!("telling the core which UI this is: {e}");
    }
    crate::remote::software::finish_pending_revoke(&core).await;
    // Presses made while offline would otherwise fire in a burst on reconnect.
    while actions.try_recv().is_ok() {}
    serve(weak, actions, front, Link::Core(core), events, system, wifi).await
}

/// The session proper, over a link to the remote: `run`'s core, or the demo's stand-in.
pub(crate) async fn serve(
    weak: &slint::Weak<AppWindow>,
    actions: &mut mpsc::UnboundedReceiver<UiAction>,
    front: &mut Frontend,
    link: Link,
    mut events: mpsc::Receiver<crate::coreapi::Event>,
    system: System,
    wifi: Wifi,
) -> anyhow::Result<()> {
    let mut bridge = link.bridge();
    let mut session = Session { front, system, wifi, voice: VoiceKey::default(), bridge: bridge.as_ref().map(|r| r.handle.clone()), links_down: false };
    session.show(weak);
    set_status(weak, true, String::new());

    let overlay = Arc::new(AtomicU64::new(0));
    let (later_tx, mut later_rx) = mpsc::unbounded_channel::<Later>();
    software::run(session.front.software.on_connect(Instant::now()), &link, &later_tx, weak);
    {
        let (link, later) = (link.clone(), later_tx.clone());
        tokio::spawn(async move {
            match link.localization().await {
                Ok(cfg) => drop(later.send(Later::Localization(cfg))),
                Err(e) => tracing::warn!("the remote's language and time zone: {e}"),
            }
            match link.time_zones().await {
                Ok(names) => drop(later.send(Later::TimeZones(names))),
                Err(e) => tracing::warn!("the core's time zones: {e}"),
            }
        });
    }
    let keys = link.backlight();
    let refresh_wifi = |delay: Duration| {
        let (link, tx) = (link.clone(), later_tx.clone());
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            let _ = tx.send(Later::Wifi(link.scan().await));
        });
    };
    let mut tick = tokio::time::interval(CLOCK_TICK);
    let mut changes = session.front.host.changes();
    let mut reported_volume = session.front.host.volume().map(|v| v.level);
    let mut volume_gate = slider::Pacer::new(Duration::from_millis(settings::get().volume_interval_ms.unwrap_or(DEFAULT_VOLUME_GAP_MS)), VOLUME_MAX_WAIT);
    // Spawns the timer a `Send::Later` asks for, or sends at once.
    let pace = |gate: &mut slider::Pacer, send: slider::Send, host: &Host| match send {
        slider::Send::Now(v) => {
            tracing::info!("slider volume {v} (from {} moves)", gate.take_merged());
            host.send_volume(VolumeIntent::Set(v));
        }
        slider::Send::Later(wait) => {
            let tx = later_tx.clone();
            tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                let _ = tx.send(Later::SendVolume);
            });
        }
        slider::Send::Wait => {}
    };
    loop {
        tokio::select! {
            _ = tick.tick() => {
                if session.wifi.join_timed_out(Instant::now()) {
                    let _ = later_tx.send(Later::Joined(Outcome::TimedOut));
                }
                software::run(session.front.software.tick(Instant::now()), &link, &later_tx, weak);
                if let Some(server) = crate::clock::change(|c| c.due(Instant::now())) {
                    let (link, later) = (link.clone(), later_tx.clone());
                    tokio::spawn(async move {
                        let answer = link.time_offset(&server).await;
                        let _ = later.send(Later::TimeSynced { server, answer });
                    });
                }
                if crate::statistics::enabled() {
                    crate::statistics::tick(session.system.awake, !session.wifi.ssid.is_empty());
                }
                session.show(weak);
            }
            Ok(()) = changes.changed() => {
                session.front.follow_device();
                let level = session.front.host.volume().map(|v| v.level);
                if level != reported_volume {
                    reported_volume = level;
                    if let Some(v) = level {
                        let send = volume_gate.reported(v, Instant::now());
                        pace(&mut volume_gate, send, &session.front.host);
                    }
                }
                session.show(weak);
            }
            Some(event) = next_bridge(&mut bridge) => {
                let todo = session.voice.bridge(event);
                session.voice_do(&link, &later_tx, todo);
                session.show(weak);
            }
            Some(later) = later_rx.recv() => {
                match later {
                    Later::VoiceStartDue(s) => {
                        let todo = session.voice.start_due(s);
                        session.voice_do(&link, &later_tx, todo);
                    }
                    Later::VoiceEndDue(s) => {
                        let todo = session.voice.end_due(s);
                        session.voice_do(&link, &later_tx, todo);
                    }
                    Later::Wifi(found) => session.wifi.found(found),
                    Later::PowerSaving(cfg) => session.system.power_saving = Some(cfg),
                    // A language r3cui has no words for keeps the one it speaks.
                    Later::Localization(cfg) => {
                        match crate::i18n::find(&cfg.language_code) {
                            Some(index) => crate::view::language::speak(weak, index),
                            None => tracing::info!("the remote speaks {}, which r3cui does not", cfg.language_code),
                        }
                        crate::clock::change(|c| c.localized(&cfg.time_zone, cfg.time_format_24h));
                    }
                    Later::TimeZones(names) => crate::clock::change(|c| c.zones_named(names)),
                    Later::TimeSynced { server, answer } => crate::clock::change(|c| c.synced(&server, answer, Instant::now())),
                    Later::Targets { driver, kind, targets } => {
                        let front = &mut *session.front;
                        if front.settings.targets_loaded(&driver, kind, targets) {
                            front.save_known();
                        }
                    }
                    Later::PairStarted(started) => {
                        let front = &mut *session.front;
                        let effect = match started {
                            Ok(pairer) => {
                                front.pairer = Some(pairer);
                                front.settings.pair_started(Ok(()), &front.host)
                            }
                            Err(e) => front.settings.pair_started(Err(e), &front.host),
                        };
                        session.run(weak, effect, &later_tx);
                    }
                    Later::PairChecked(checked, pairer) => {
                        let front = &mut *session.front;
                        if checked == Err(PairError::WrongCode) {
                            front.pairer = Some(pairer);
                        }
                        let effect = front.settings.pair_checked(checked, &front.host);
                        session.run(weak, effect, &later_tx);
                    }
                    Later::Software(event) => software::run(session.front.software.on_event(event, Instant::now()), &link, &later_tx, weak),
                    Later::SendVolume => {
                        let send = volume_gate.due(Instant::now());
                        pace(&mut volume_gate, send, &session.front.host);
                    }
                    Later::Joined(outcome) => {
                        if session.end_join(&link, weak, outcome) && outcome == Outcome::Joined {
                            refresh_wifi(WIFI_REFRESH_AFTER_JOIN);
                        }
                    }
                    Later::JoinStatus(status) => {
                        if session.wifi.joined_by(&status) && session.end_join(&link, weak, Outcome::Joined) {
                            refresh_wifi(WIFI_REFRESH_AFTER_JOIN);
                        }
                    }
                }
                session.show(weak);
            }
            ev = events.recv() => {
                let Some(ev) = ev else { break };
                tracing::debug!(msg = %ev.msg, cat = ?ev.cat, data = %ev.data, "event");
                match ev.typed() {
                    CoreEvent::PowerModeChange(p) => {
                        if let (true, Some(keys)) = (session.system.on_power_mode(&p), keys.clone()) {
                            keys.repaint();
                            // The core restores its own idea of the keys as it wakes; paint over it again once it has.
                            tokio::spawn(async move {
                                tokio::time::sleep(KEYS_REPAINT_AFTER_WAKE).await;
                                keys.repaint();
                            });
                        }
                        session.show(weak);
                    }
                    CoreEvent::BatteryStatus(b) => {
                        session.system.on_battery(&b);
                        session.show(weak);
                    }
                    CoreEvent::WifiChange(w) => {
                        let response = session.wifi.on_event(&w);
                        if let Some(outcome) = response.outcome {
                            let _ = later_tx.send(Later::Joined(outcome));
                        }
                        if response.check {
                            let (link, tx) = (link.clone(), later_tx.clone());
                            tokio::spawn(async move {
                                if let Some(status) = link.wifi_status().await {
                                    let _ = tx.send(Later::JoinStatus(status));
                                }
                            });
                        }
                        if response.refresh {
                            refresh_wifi(Duration::ZERO);
                        }
                    }
                    CoreEvent::SoftwareUpdate(update) => {
                        let commands = session.front.software.on_event(software::Event::FirmwareUpdate(update), Instant::now());
                        software::run(commands, &link, &later_tx, weak);
                        session.show(weak);
                    }
                    CoreEvent::Assistant(_) | CoreEvent::Other => {}
                }
            }
            Some(action) = actions.recv() => {
                let front = &mut *session.front;
                match action {
                    UiAction::Button(b) => match b.route() {
                        // The overlay says why, and nothing is sent.
                        Some(Route::Volume(_)) if !global::ready(&front.host, session.links_down, Role::Volume) => flash_volume(weak, &overlay),
                        Some(Route::Volume(VolumeKey::Mute)) => {
                            flash_volume(weak, &overlay);
                            let muted = front.global.view(&front.host).muted;
                            front.global.toggle_mute(&front.host, muted);
                        }
                        Some(Route::Volume(key)) => {
                            flash_volume(weak, &overlay);
                            feedback::play(feedback::VOLUME);
                            front.host.send_volume(if key == VolumeKey::Up { VolumeIntent::Up } else { VolumeIntent::Down });
                        }
                        Some(Route::Remote(key)) if !front.host.key(front.current().as_ref(), key) => {
                            tracing::info!("{key:?}: nothing in this input's remote slot");
                        }
                        Some(Route::Remote(_)) => {}
                        None => {}
                    },
                    UiAction::Hold(button) => {
                        front.host.run_hold(button);
                    }
                    UiAction::PlayPause => {
                        front.host.send_ui(front.current().as_ref(), UiIntent::PlayPause);
                    }
                    UiAction::Seek(by) => {
                        front.host.send_ui(front.current().as_ref(), UiIntent::Seek(by));
                    }
                    UiAction::OpenPicker(p) => {
                        let (rows, current) = tracks(front.stage().media.as_ref(), p);
                        show_tracks(weak, rows, current);
                    }
                    UiAction::PickTrack(p, i) => {
                        let intent = match p {
                            Picker::Audio => UiIntent::Audio(i),
                            Picker::Subtitles => UiIntent::Subtitle(i.checked_sub(1)),
                        };
                        front.host.send_ui(front.current().as_ref(), intent);
                    }
                    UiAction::SelectInput(id) => front.select(id),
                    UiAction::Power(what) => link.system_command(match what {
                        PowerAction::Restart => SystemCommand::Reboot,
                        PowerAction::PowerOff => SystemCommand::PowerOff,
                    }),
                    UiAction::PowerHeld if !global::ready(&front.host, session.links_down, Role::Power) => {}
                    UiAction::PowerHeld => {
                        let on = front.global.view(&front.host).on;
                        front.global.toggle_power(&front.host, on);
                    }
                    UiAction::Backlight(wanted) => {
                        if let Some(keys) = &keys {
                            keys.show(wanted);
                        }
                    }
                    UiAction::Display { brightness, auto } => link.set_display(brightness, auto),
                    UiAction::VoiceKey { down: true } if !global::ready(&front.host, session.links_down, Role::Voice) => {}
                    UiAction::VoiceKey { down } => {
                        let todo = if down { session.voice.press(Instant::now(), session.front.host.voice().as_ref()) } else { session.voice.release(Instant::now(), link.voice_grace()) };
                        session.voice_do(&link, &later_tx, todo);
                    }
                    UiAction::Wake => link.wake(),
                    UiAction::VoiceDismiss => session.voice.dismiss(session.front.host.voice().as_ref()),
                    UiAction::Slider(gesture) if crate::app::onboarding::strip_goes(crate::app::onboarding::on_screen(), &gesture) == crate::app::onboarding::Strip::Tour => {
                        let weak = weak.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(app) = weak.upgrade() {
                                match gesture {
                                    slider::Gesture::Steps(n) => app.global::<crate::Onboard>().invoke_slide(n),
                                    slider::Gesture::DoubleTap => app.global::<crate::Onboard>().invoke_toggle_mute(),
                                }
                            }
                        });
                    }
                    UiAction::Slider(_) if !global::ready(&front.host, session.links_down, Role::Volume) => flash_volume(weak, &overlay),
                    UiAction::Slider(slider::Gesture::Steps(n)) => {
                        let g = front.global.view(&front.host);
                        let v = slide(g.volume, n, g.volume_max);
                        feedback::play(if v == g.volume { feedback::SLIDER_LIMIT } else { feedback::VOLUME });
                        front.global.slide_to(v);
                        flash_volume(weak, &overlay);
                        let send = volume_gate.offer(v, Instant::now());
                        pace(&mut volume_gate, send, &front.host);
                    }
                    UiAction::Slider(slider::Gesture::DoubleTap) => {
                        feedback::play(feedback::SLIDER_MUTE);
                        flash_volume(weak, &overlay);
                        let muted = front.global.view(&front.host).muted;
                        front.global.toggle_mute(&front.host, muted);
                    }
                    UiAction::WifiBand => {
                        link.toggle_band(&mut session.wifi).await;
                        // The remote reconnects on the new band; look again once it has.
                        refresh_wifi(link.settle(WIFI_REFRESH_AFTER_BAND_SWITCH));
                    }
                    UiAction::WifiScan => {
                        link.start_scan(&mut session.wifi);
                        // The saved networks need no scan.
                        refresh_wifi(Duration::ZERO);
                        // SCAN_COMPLETED normally brings the results sooner; this covers a missed event.
                        refresh_wifi(link.settle(WIFI_REFRESH_AFTER_SCAN));
                    }
                    UiAction::WifiRefresh => refresh_wifi(Duration::ZERO),
                    UiAction::WifiJoin { ssid, hex, password, saved } => session.join(&link, Request { ssid, hex, password, saved }, &later_tx).await,
                    UiAction::WifiDisconnect => {
                        link.disconnect();
                        refresh_wifi(link.settle(WIFI_REFRESH_AFTER_ACTION));
                    }
                    UiAction::WifiForget(id) => {
                        link.forget_saved(id);
                        refresh_wifi(link.settle(WIFI_REFRESH_AFTER_ACTION));
                    }
                    UiAction::WifiRetry => {
                        if let Some(request) = session.wifi.last.clone() {
                            session.join(&link, request, &later_tx).await;
                        }
                    }
                    UiAction::WifiCancel => {
                        if let Some(attempt) = session.wifi.end_join() {
                            link.forget(&attempt);
                        }
                    }
                    UiAction::Integrations(action) => session.settings(weak, action, &later_tx),
                    UiAction::Reset => front.reset(),
                    UiAction::Software(action) => software::run(front.software.act(action, Instant::now()), &link, &later_tx, weak),
                    UiAction::PowerSaving(setting, index) => {
                        let next = session.system.power_saving.and_then(|cfg| crate::remote::power_saving::picked(cfg, setting, index));
                        if let Some(next) = next {
                            let (link, later) = (link.clone(), later_tx.clone());
                            tokio::spawn(async move {
                                match link.set_power_saving(next).await {
                                    Ok(cfg) => drop(later.send(Later::PowerSaving(cfg))),
                                    Err(e) => tracing::warn!("set_power_saving_cfg: {e}"),
                                }
                            });
                        }
                    }
                    UiAction::Language(index) => {
                        crate::view::language::speak(weak, index);
                        let (link, code) = (link.clone(), crate::i18n::LANGUAGES[crate::i18n::current()].code);
                        tokio::spawn(async move {
                            if let Err(e) = link.set_language(code).await {
                                tracing::warn!("setting the remote's language to {code}: {e}");
                            }
                        });
                    }
                    UiAction::Clock(action) => {
                        let tell = crate::clock::change(|c| c.act(action, chrono::Utc::now()));
                        if let Err(e) = crate::clock::save(&data_dir()) {
                            tracing::warn!("the clock's settings were not saved: {e}");
                        }
                        let link = link.clone();
                        tokio::spawn(async move {
                            let told = match tell {
                                crate::clock::Tell::Nothing => Ok(()),
                                crate::clock::Tell::Zone(name) => link.set_time_zone(name).await,
                                crate::clock::Tell::H24(h24) => link.set_time_format(h24).await,
                            };
                            if let Err(e) = told {
                                tracing::warn!("set_localization_cfg: {e}");
                            }
                        });
                    }
                    UiAction::Web(call, reply) => {
                        let _ = reply.send(front.web(call));
                    }
                    #[cfg(feature = "demo")]
                    UiAction::DemoKey(key) => crate::app::demo::toggle(key, &mut session.system, &mut session.links_down),
                    #[cfg(not(feature = "demo"))]
                    UiAction::DemoKey(_) => {}
                }
                session.show(weak);
            }
        }
    }
    Ok(())
}

/// The bridge's next event; never resolves without a bridge.
async fn next_bridge(bridge: &mut Option<r3cui_bridge::link::Link>) -> Option<r3cui_bridge::link::LinkEvent> {
    match bridge {
        Some(r) => r.events.recv().await,
        None => std::future::pending().await,
    }
}
