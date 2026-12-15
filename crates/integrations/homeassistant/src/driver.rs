//! The Home Assistant driver, on r3cui's own client: a media player as global volume, source and power, Assist
//! as the voice, and scripts, buttons and scenes a key can run.

use r3cui_sdk::api::*;
use r3cui_sdk::DriverEntry;
use r3cui_sdk::run::{follow, in_order};
use crate::{AssistEvent, EndStage, EntityId, EntityState, HaConfig, HaHandle, HaService, HaState, Link, MediaPlayer, VoiceError, VoiceRun};
use std::time::Duration;
use std::collections::BTreeSet;
use std::sync::Mutex;
use tokio::sync::watch;

pub mod field {
    pub const URL: &str = "url";
    pub const TOKEN: &str = "token";
    pub const SELF_SIGNED: &str = "self_signed";
}

pub static SPEC: Spec = Spec {
    id: "homeassistant",
    name: "Home Assistant",
    trademark: Trademark::None,
    // Simple Icons (CC0); the mark is Home Assistant's.
    icon: "M22.939 10.627 13.061.749a1.505 1.505 0 0 0-2.121 0l-9.879 9.878C.478 11.21 0 12.363 0 13.187v9c0 .826.675 1.5 1.5 1.5h9.227l-4.063-4.062a2.034 2.034 0 0 1-.664.113c-1.13 0-2.05-.92-2.05-2.05s.92-2.05 2.05-2.05 2.05.92 2.05 2.05c0 .233-.041.456-.113.665l3.163 3.163V9.928a2.05 2.05 0 0 1-1.15-1.84c0-1.13.92-2.05 2.05-2.05s2.05.92 2.05 2.05a2.05 2.05 0 0 1-1.15 1.84v8.127l3.146-3.146A2.051 2.051 0 0 1 18 12.239c1.13 0 2.05.92 2.05 2.05s-.92 2.05-2.05 2.05c-.25 0-.488-.047-.709-.13L12.9 20.602v3.088h9.6c.825 0 1.5-.675 1.5-1.5v-9c0-.825-.477-1.977-1.061-2.561z",
    fields: &[
        Field { key: field::URL, label: "Address", kind: FieldKind::Url, required: true, default: Some("http://homeassistant.local:8123") },
        Field { key: field::TOKEN, label: "Access token", kind: FieldKind::Secret, required: true, default: None },
        Field { key: field::SELF_SIGNED, label: "Allow self-signed certificate", kind: FieldKind::Toggle, required: false, default: None },
    ],
    provides: Provides { global: true, remote: false, ui: false, power: false, voice: true, actions: true },
    address: Some(field::URL),
    pairing: None,
};

/// What the app lists to carry this integration.
pub const INTEGRATION: r3cui_sdk::Integration = r3cui_sdk::Integration { spec: &SPEC, start: |e| std::sync::Arc::new(HomeAssistant::start(e)) };

/// The top of a media player's volume.
const FULL: i32 = 100;
/// How long Home Assistant may take to hear and answer once the audio starts.
const VOICE_TIMEOUT: Duration = Duration::from_secs(30);

pub struct HomeAssistant {
    ha: HaHandle,
    status: watch::Receiver<Status>,
    /// Every entity some port reads, so one subscription covers them all.
    watched: Mutex<BTreeSet<EntityId>>,
}

impl HomeAssistant {
    pub fn start(entry: &DriverEntry) -> Self {
        let watched: BTreeSet<EntityId> = BTreeSet::new();
        let cfg = HaConfig::new(entry.text(field::URL).unwrap_or_default(), entry.text(field::TOKEN).unwrap_or_default()).self_signed(entry.flag(field::SELF_SIGNED));
        let ha = HaService::start(cfg, watched.iter().cloned().collect());

        let (status_tx, status) = watch::channel(Status::new(Health::Connecting));
        follow(ha.state(), status_tx, |s: &HaState| status_of(&s.link));
        Self { ha, status, watched: Mutex::new(watched) }
    }

    fn watch(&self, id: &EntityId) {
        let mut watched = self.watched.lock().unwrap();
        if watched.insert(id.clone()) {
            self.ha.watch(watched.iter().cloned().collect());
        }
    }
}

/// The entity domains a target field of this kind lists.
fn domains(kind: TargetKind) -> &'static [&'static str] {
    use crate::protocol::domain::*;
    match kind {
        TargetKind::MediaPlayer => &[MEDIA_PLAYER],
        TargetKind::Light => &[LIGHT],
        TargetKind::Select => &[SELECT, INPUT_SELECT],
        TargetKind::Sensor => &[SENSOR, INPUT_NUMBER],
        // Pipelines are not entities: `targets` asks for them by name.
        TargetKind::Pipeline => &[],
        TargetKind::Script => &[SCRIPT],
        TargetKind::Button => &[BUTTON],
        TargetKind::Scene => &[SCENE],
    }
}

fn status_of(link: &Link) -> Status {
    match link {
        Link::Unconfigured => Status::with(Health::NotSetUp, "Address or token missing"),
        Link::Connecting => Status::new(Health::Connecting),
        Link::Up => Status::new(Health::Up),
        Link::Down { .. } => Status::new(Health::Down),
        Link::Rejected(_) => Status::with(Health::Down, "Token rejected"),
    }
}

fn volume_of(s: &HaState, target: &EntityId) -> Option<Volume> {
    let player = MediaPlayer(s.entities.get(target)?);
    Some(Volume { level: (player.volume_level()? * 100.0).round() as i32, max: FULL, muted: player.muted().unwrap_or(false) })
}

fn power_of(s: &HaState, target: &EntityId) -> Option<Power> {
    Some(Power { on: MediaPlayer(s.entities.get(target)?).is_on() })
}

fn sources_of(s: &HaState, target: &EntityId) -> Option<Sources> {
    let player = MediaPlayer(s.entities.get(target)?);
    Some(Sources {
        current: player.source().unwrap_or_default().to_string(),
        list: player.source_list().into_iter().map(String::from).collect(),
    })
}

fn current(session: u32, run: &Option<(u32, VoiceRun)>) -> Option<&VoiceRun> {
    run.as_ref().filter(|(s, _)| *s == session).map(|(_, r)| r)
}

async fn voice_intent(ha: &HaHandle, pipeline: Option<&str>, view: &watch::Sender<Option<Voice>>, run: &mut Option<(u32, VoiceRun)>, intent: VoiceIntent) {
    match intent {
        VoiceIntent::Start { session, sample_rate } => {
            // Dropping a run that is still going cancels it in Home Assistant.
            *run = None;
            view.send_replace(Some(Voice { session, ..Voice::default() }));
            match ha.run_voice(pipeline, sample_rate, EndStage::Intent, VOICE_TIMEOUT).await {
                Ok(r) => *run = Some((session, r)),
                Err(e) => {
                    tracing::warn!("home assistant voice: {e}");
                    view.send_modify(|v| {
                        if let Some(v) = v.as_mut().filter(|v| v.session == session) {
                            v.phase = VoicePhase::Failed(VoiceFailure::ServiceUnavailable);
                        }
                    });
                }
            }
        }
        VoiceIntent::Audio { session, pcm } => {
            if let Some(r) = current(session, run) {
                if let Err(e) = r.send_audio(&pcm) {
                    tracing::warn!("home assistant voice: sending audio: {e}");
                }
            }
        }
        VoiceIntent::End { session } => {
            if let Some(r) = current(session, run) {
                let _ = r.end_audio();
            }
            view.send_modify(|v| {
                if let Some(v) = v.as_mut().filter(|v| v.session == session && v.phase == VoicePhase::Listening) {
                    v.phase = VoicePhase::Thinking;
                }
            });
        }
        VoiceIntent::Cancel { session } => {
            if current(session, run).is_some() {
                *run = None;
            }
            view.send_if_modified(|v| v.take_if(|v| v.session == session).is_some());
        }
    }
}

/// The next event of the run going on, `None` inside when it ended without one; never resolves without a run.
async fn next_event(run: &mut Option<(u32, VoiceRun)>) -> Option<(u32, Option<AssistEvent>)> {
    match run {
        Some((session, r)) => Some((*session, r.next().await)),
        None => std::future::pending().await,
    }
}

fn answer(v: &mut Voice, event: Option<AssistEvent>) {
    match event {
        Some(AssistEvent::Heard { text }) => v.heard = text,
        Some(AssistEvent::Answer { text, success }) => {
            v.answer = text;
            v.phase = VoicePhase::Answered { success };
        }
        Some(AssistEvent::Failed { code, .. }) => v.phase = VoicePhase::Failed(failure(code)),
        Some(AssistEvent::Finished) | None if !matches!(v.phase, VoicePhase::Answered { .. } | VoicePhase::Failed(_)) => {
            v.phase = VoicePhase::Failed(VoiceFailure::Unexpected);
        }
        _ => {}
    }
}

fn failure(code: VoiceError) -> VoiceFailure {
    match code {
        VoiceError::Timeout => VoiceFailure::Timeout,
        VoiceError::NoTextRecognized => VoiceFailure::NoTextRecognized,
        VoiceError::InvalidAudio => VoiceFailure::InvalidAudio,
        VoiceError::ServiceUnavailable => VoiceFailure::ServiceUnavailable,
        VoiceError::Unexpected => VoiceFailure::Unexpected,
    }
}

impl Driver for HomeAssistant {
    fn spec(&self) -> &'static Spec {
        &SPEC
    }

    fn status(&self) -> watch::Receiver<Status> {
        self.status.clone()
    }

    fn volume(&self, target: &str) -> Option<VolumePort> {
        let target = EntityId::from(target);
        self.watch(&target);
        // Filled from what is known now, so a new binding shows at once.
        let (view, mut intents, port) = port(volume_of(&self.ha.state().borrow(), &target));
        follow(self.ha.state(), view, {
            let target = target.clone();
            move |s: &HaState| volume_of(s, &target)
        });
        let ha = self.ha.clone();
        tokio::spawn(async move {
            while let Some(intent) = intents.recv().await {
                let (ha, t) = (ha.clone(), target.clone());
                let what = format!("{t} {intent:?}");
                match intent {
                    VolumeIntent::Up => in_order(what, async move { ha.volume_up(&t).await }).await,
                    VolumeIntent::Down => in_order(what, async move { ha.volume_down(&t).await }).await,
                    VolumeIntent::Set(level) => in_order(what, async move { ha.volume_set(&t, f64::from(level) / 100.0).await }).await,
                    VolumeIntent::Mute(muted) => in_order(what, async move { ha.volume_mute(&t, muted).await }).await,
                }
            }
        });
        Some(port)
    }

    fn source(&self, target: &str) -> Option<SourcePort> {
        let target = EntityId::from(target);
        self.watch(&target);
        let (view, mut intents, port) = port(sources_of(&self.ha.state().borrow(), &target));
        follow(self.ha.state(), view, {
            let target = target.clone();
            move |s: &HaState| sources_of(s, &target)
        });
        let ha = self.ha.clone();
        tokio::spawn(async move {
            while let Some(intent) = intents.recv().await {
                let (ha, t) = (ha.clone(), target.clone());
                let what = format!("{t} {intent:?}");
                match intent {
                    SourceIntent::Select(name) => in_order(what, async move { ha.select_source(&t, &name).await }).await,
                }
            }
        });
        Some(port)
    }

    fn power(&self, target: &str) -> Option<PowerPort> {
        let target = EntityId::from(target);
        self.watch(&target);
        let (view, mut intents, port) = port(power_of(&self.ha.state().borrow(), &target));
        follow(self.ha.state(), view, {
            let target = target.clone();
            move |s: &HaState| power_of(s, &target)
        });
        let ha = self.ha.clone();
        tokio::spawn(async move {
            while let Some(intent) = intents.recv().await {
                let (ha, t) = (ha.clone(), target.clone());
                let what = format!("{t} {intent:?}");
                match intent {
                    PowerIntent::Set(true) => in_order(what, async move { ha.turn_on(&t).await }).await,
                    PowerIntent::Set(false) => in_order(what, async move { ha.turn_off(&t).await }).await,
                }
            }
        });
        Some(port)
    }

    fn activate(&self, target: &str) -> Option<ActivatePort> {
        let target = EntityId::from(target);
        let (tx, mut intents) = tokio::sync::mpsc::unbounded_channel();
        let ha = self.ha.clone();
        tokio::spawn(async move {
            while let Some(Activate) = intents.recv().await {
                let (ha, t) = (ha.clone(), target.clone());
                in_order(format!("activate {target}"), async move { ha.activate(&t).await }).await;
            }
        });
        Some(tx)
    }

    /// `target` is an Assist pipeline's id; empty is Home Assistant's preferred one.
    fn voice(&self, target: &str) -> Option<VoicePort> {
        let pipeline = (!target.is_empty()).then(|| target.to_string());
        let (view, mut intents, port) = port(None);
        let ha = self.ha.clone();
        tokio::spawn(async move {
            let mut run: Option<(u32, VoiceRun)> = None;
            loop {
                tokio::select! {
                    intent = intents.recv() => {
                        let Some(intent) = intent else { break };
                        voice_intent(&ha, pipeline.as_deref(), &view, &mut run, intent).await;
                    }
                    Some((session, event)) = next_event(&mut run) => {
                        let ended = event.as_ref().is_none_or(|e| matches!(e, AssistEvent::Finished | AssistEvent::Failed { .. }));
                        view.send_modify(|v| {
                            if let Some(v) = v.as_mut().filter(|v| v.session == session) {
                                answer(v, event);
                            }
                        });
                        if ended {
                            run = None;
                        }
                    }
                }
            }
        });
        Some(port)
    }

    fn targets(&self, kind: TargetKind) -> Targets<'_> {
        Box::pin(async move {
            if kind == TargetKind::Pipeline {
                let pipelines = self.ha.pipelines().await.map_err(|e| tracing::warn!("home assistant pipelines: {e}")).unwrap_or_default();
                return pipelines.list.into_iter().map(|p| Target { id: p.id, name: p.name }).collect();
            }
            let domains = domains(kind);
            let states = self.ha.states().await.map_err(|e| tracing::warn!("home assistant entities: {e}")).unwrap_or_default();
            let mut found: Vec<Target> = states
                .into_iter()
                .filter(|(id, _)| domains.contains(&id.domain()))
                .map(|(id, s): (EntityId, EntityState)| Target { name: s.friendly_name().unwrap_or(id.as_str()).to_string(), id: id.as_str().to_string() })
                .collect();
            found.sort_by_key(|t| t.name.to_lowercase());
            found
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use r3cui_sdk::testing::{entry, until};
    use crate::testing::FakeHa;
    use serde_json::json;

    fn receiver() -> serde_json::Value {
        json!({ "source_list": ["KODI", "NET", "PLAYSTATION 5"], "volume_level": 0.56, "is_volume_muted": false, "source": "KODI", "supported_features": 69004 })
    }

    async fn driver(fake: &FakeHa) -> HomeAssistant {
        let cfg = fake.config();
        let fields = [(field::URL, cfg.url.as_str()), (field::TOKEN, cfg.token.as_str())];
        HomeAssistant::start(&entry(&SPEC, &fields))
    }

    #[tokio::test]
    async fn the_receiver_as_volume_and_source() {
        let fake = FakeHa::start("token").await;
        fake.set_entity("media_player.receiver", "on", receiver());
        let ha = driver(&fake).await;
        let mut status = ha.status();
        until(&mut status, |s| s.health == Health::Up).await;

        let volume = ha.volume("media_player.receiver").unwrap();
        let v = until(&mut volume.view.clone(), Option::is_some).await.unwrap();
        assert_eq!((v.level, v.max, v.muted), (56, FULL, false));
        let source = ha.source("media_player.receiver").unwrap();
        let s = until(&mut source.view.clone(), Option::is_some).await.unwrap();
        assert_eq!((s.current.as_str(), s.list.len()), ("KODI", 3));
        let power = ha.power("media_player.receiver").unwrap();
        assert_eq!(until(&mut power.view.clone(), Option::is_some).await, Some(Power { on: true }));

        volume.send(VolumeIntent::Set(40));
        until(&mut volume.view.clone(), |v| v.as_ref().is_some_and(|v| v.level == 40)).await;
        volume.send(VolumeIntent::Mute(true));
        until(&mut volume.view.clone(), |v| v.as_ref().is_some_and(|v| v.muted)).await;
        source.send(SourceIntent::Select("NET".into()));
        until(&mut source.view.clone(), |s| s.as_ref().is_some_and(|s| s.current == "NET")).await;
        power.send(PowerIntent::Set(false));
        until(&mut power.view.clone(), |p| *p == Some(Power { on: false })).await;
        let services: Vec<String> = fake.calls().into_iter().map(|(d, s, _)| format!("{d}.{s}")).collect();
        assert_eq!(services, ["media_player.volume_set", "media_player.volume_mute", "media_player.select_source", "media_player.turn_off"]);
    }

    #[tokio::test]
    async fn voice_goes_to_the_assist_pipeline_and_the_answer_comes_back() {
        use crate::protocol::assist::EventType;
        let fake = FakeHa::start("token").await;
        fake.set_pipelines(&[("p1", "Home", "en")], Some("p1"));
        let ha = driver(&fake).await;
        until(&mut ha.status(), |s| s.health == Health::Up).await;
        let targets = ha.targets(TargetKind::Pipeline).await;
        assert_eq!(targets, [Target { id: "p1".into(), name: "Home".into() }]);

        let voice = ha.voice("p1").unwrap();
        voice.send(VoiceIntent::Start { session: 3, sample_rate: 16000 });
        voice.send(VoiceIntent::Audio { session: 3, pcm: vec![1, 2] });
        voice.send(VoiceIntent::Audio { session: 9, pcm: vec![9] });
        voice.send(VoiceIntent::End { session: 3 });
        let v = until(&mut voice.view.clone(), |v| v.as_ref().is_some_and(|v| v.phase == VoicePhase::Thinking)).await.unwrap();
        assert_eq!(v.session, 3);
        let id = FakeHa::stt_binary_handler_id();
        for _ in 0..200 {
            if fake.audio_frames().len() >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(fake.audio_frames(), [vec![id, 1, 2], vec![id]], "another session's audio is not sent");
        assert_eq!(fake.voice_runs()[0]["pipeline"], "p1");

        fake.run_event(EventType::SttEnd, json!({ "stt_output": { "text": "lights on" } }));
        fake.run_event(EventType::IntentEnd, json!({ "intent_output": { "response": { "response_type": "action_done", "speech": { "plain": { "speech": "Turned on the lights" } } } } }));
        fake.run_event(EventType::RunEnd, json!({}));
        let v = until(&mut voice.view.clone(), |v| v.as_ref().is_some_and(|v| matches!(v.phase, VoicePhase::Answered { .. }))).await.unwrap();
        assert_eq!((v.heard.as_str(), v.answer.as_str(), v.phase), ("lights on", "Turned on the lights", VoicePhase::Answered { success: true }));

        voice.send(VoiceIntent::Start { session: 4, sample_rate: 16000 });
        voice.send(VoiceIntent::Cancel { session: 4 });
        until(&mut voice.view.clone(), Option::is_none).await;
    }

    #[tokio::test]
    async fn a_bad_token_says_so() {
        let fake = FakeHa::start("right").await;
        let ha = HomeAssistant::start(&entry(&SPEC, &[(field::URL, &fake.config().url), (field::TOKEN, "wrong")]));
        let s = until(&mut ha.status(), |s| s.health == Health::Down).await;
        assert_eq!(s.word(), "Token rejected");
    }

    #[tokio::test]
    async fn pickers_list_entities_by_kind() {
        let fake = FakeHa::start("token").await;
        fake.set_entity("media_player.receiver", "on", json!({ "friendly_name": "Theater Receiver" }));
        fake.set_entity("light.keys", "on", json!({}));
        let ha = driver(&fake).await;
        until(&mut ha.status(), |s| s.health == Health::Up).await;
        let players = ha.targets(TargetKind::MediaPlayer).await;
        assert_eq!(players, [Target { id: "media_player.receiver".into(), name: "Theater Receiver".into() }]);
    }

    #[tokio::test]
    async fn scripts_buttons_and_scenes_are_listed_and_run() {
        let fake = FakeHa::start("token").await;
        fake.set_entity("script.goodnight", "off", json!({ "friendly_name": "Goodnight" }));
        fake.set_entity("button.garage", "unknown", json!({ "friendly_name": "Garage door" }));
        fake.set_entity("scene.dim", "unknown", json!({ "friendly_name": "Dim lights" }));
        let ha = driver(&fake).await;
        until(&mut ha.status(), |s| s.health == Health::Up).await;
        assert_eq!(ha.targets(TargetKind::Script).await, [Target { id: "script.goodnight".into(), name: "Goodnight".into() }]);
        assert_eq!(ha.targets(TargetKind::Button).await, [Target { id: "button.garage".into(), name: "Garage door".into() }]);
        assert_eq!(ha.targets(TargetKind::Scene).await, [Target { id: "scene.dim".into(), name: "Dim lights".into() }]);

        for id in ["script.goodnight", "button.garage", "scene.dim"] {
            ha.activate(id).unwrap().send(Activate).unwrap();
        }
        for _ in 0..200 {
            if fake.calls().len() >= 3 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let calls: Vec<String> = fake.calls().into_iter().map(|(d, s, _)| format!("{d}.{s}")).collect();
        assert_eq!(calls, ["script.turn_on", "button.press", "scene.turn_on"]);
    }
}
