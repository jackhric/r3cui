//! The Apple TV driver, on r3cui's own client (`crates/integrations/appletv`): the box's buttons in an input's remote slot, what
//! it is playing on its screen slot, and its sleep and wake as global power.

use crate::{connect, AppleTvHandle, Credentials, Endpoint, HidCommand, Link, MediaCommand, TvState, CODE_LEN};
use r3cui_sdk::api::*;
use r3cui_sdk::run::follow;
use r3cui_sdk::DriverEntry;
use std::future::Future;
use std::pin::Pin;
use tokio::sync::{mpsc, watch};

pub mod field {
    pub const HOST: &str = "host";
    pub const CREDENTIALS: &str = "credentials";
    /// The Companion port found at pairing, for when the TV is too asleep to be asked.
    pub const PORT: &str = "port";
}

/// What the box lists the paired remote as.
const CLIENT_NAME: &str = "r3cui";

pub static SPEC: Spec = Spec {
    id: "appletv",
    name: "Apple TV",
    trademark: Trademark::Registered,
    // Apple's mark, from the simple-icons set (CC0).
    icon: "M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701",
    fields: &[
        Field { key: field::HOST, label: "Address", kind: FieldKind::Text, required: true, default: None },
        Field { key: field::CREDENTIALS, label: "Credentials", kind: FieldKind::Credential, required: false, default: None },
        Field { key: field::PORT, label: "Port", kind: FieldKind::Credential, required: false, default: None },
    ],
    provides: Provides { global: false, remote: true, ui: true, power: true, voice: false, actions: false },
    address: Some(field::HOST),
    pairing: Some(CodePairing { code_len: CODE_LEN }),
};

/// What the app lists to carry this integration.
pub const INTEGRATION: r3cui_sdk::Integration = r3cui_sdk::Integration { spec: &SPEC, start: |e| std::sync::Arc::new(AppleTv::start(e)) };

pub struct AppleTv {
    status: watch::Receiver<Status>,
    remote: mpsc::UnboundedSender<RemoteKey>,
    ui: UiPort,
    power: PowerPort,
    endpoint: Option<Endpoint>,
}

impl AppleTv {
    pub fn start(entry: &DriverEntry) -> Self {
        let last_port = entry.text(field::PORT).and_then(|p| p.parse().ok());
        Self::at(entry.text(field::HOST).map(|host| Endpoint::from(host).with_last_port(last_port)), entry.text(field::CREDENTIALS))
    }

    /// Starts on a given endpoint, which may name its port, with the credentials as they are stored.
    pub fn at(endpoint: Option<Endpoint>, credentials: Option<String>) -> Self {
        let (remote, mut keys) = mpsc::unbounded_channel();
        let (stage, mut ui_intents, ui) = port(Stage::default());
        let (power_view, mut power_intents, power) = port(None);
        let this = |status| Self { status, remote: remote.clone(), ui: ui.clone(), power: power.clone(), endpoint: endpoint.clone() };
        let Some(at) = endpoint.clone() else { return this(watch::channel(Status::with(Health::NotSetUp, "Address missing")).1) };
        let Some(stored) = credentials else { return this(watch::channel(Status::new(Health::NotPaired)).1) };
        let credentials: Credentials = match stored.parse() {
            Ok(credentials) => credentials,
            Err(e) => {
                tracing::warn!("appletv {}: {e}", at.host);
                return this(watch::channel(Status::with(Health::NotPaired, "Credentials unusable")).1);
            }
        };
        let tv = connect(at, &credentials);
        let (status_tx, status) = watch::channel(Status::new(Health::Connecting));
        follow(tv.watch(), status_tx, |s: &TvState| status_of(s.link));
        follow(tv.watch(), stage, stage_of);
        follow(tv.watch(), power_view, |s: &TvState| s.on().filter(|_| s.link == Link::Up).map(|on| Power { on }));
        tokio::spawn({
            let tv = tv.clone();
            async move {
                while let Some(key) = keys.recv().await {
                    if let Some(action) = action(key) {
                        act(&tv, action);
                    }
                }
            }
        });
        tokio::spawn({
            let tv = tv.clone();
            async move {
                while let Some(intent) = ui_intents.recv().await {
                    match intent {
                        UiIntent::PlayPause => act(&tv, Action::Press(HidCommand::PlayPause)),
                        UiIntent::Seek(by) => act(&tv, Action::Skip(by)),
                        // The box picks its own audio and subtitles, and plays on whether or not it is watched.
                        UiIntent::Audio(_) | UiIntent::Subtitle(_) | UiIntent::Shown(_) => {}
                    }
                }
            }
        });
        tokio::spawn(async move {
            // Sleep and wake are each their own command, so there is no state to compare before sending one.
            while let Some(PowerIntent::Set(on)) = power_intents.recv().await {
                act(&tv, Action::Press(if on { HidCommand::Wake } else { HidCommand::Sleep }));
            }
        });
        this(status)
    }
}

impl Driver for AppleTv {
    fn spec(&self) -> &'static Spec {
        &SPEC
    }

    fn status(&self) -> watch::Receiver<Status> {
        self.status.clone()
    }

    fn remote(&self) -> Option<mpsc::UnboundedSender<RemoteKey>> {
        Some(self.remote.clone())
    }

    fn ui(&self) -> Option<UiPort> {
        Some(self.ui.clone())
    }

    fn power(&self, _target: &str) -> Option<PowerPort> {
        Some(self.power.clone())
    }

    fn pair(&self) -> Option<PairStart> {
        let endpoint = self.endpoint.clone()?;
        Some(Box::pin(async move {
            let pairing = crate::pair(endpoint, CLIENT_NAME).await.map_err(|e| failed(&e))?;
            Ok(Box::new(Pairing(pairing)) as Box<dyn Pairer>)
        }))
    }
}

struct Pairing(crate::Pairing);

impl Pairer for Pairing {
    fn finish<'a>(&'a mut self, code: &'a str) -> Pin<Box<dyn Future<Output = Result<Paired, PairError>> + Send + 'a>> {
        Box::pin(async move {
            match self.0.finish(code).await {
                Ok(credentials) => Ok(vec![(field::CREDENTIALS, credentials.to_string()), (field::PORT, self.0.port().to_string())]),
                Err(crate::Error::WrongCode | crate::Error::InvalidCode) => Err(PairError::WrongCode),
                Err(e) => Err(failed(&e)),
            }
        })
    }
}

fn failed(e: &dyn std::fmt::Display) -> PairError {
    PairError::Failed(e.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Press(HidCommand),
    Media(MediaCommand),
    Skip(i32),
}

fn act(tv: &AppleTvHandle, action: Action) {
    let sent = match action {
        Action::Press(button) => tv.press(button),
        Action::Media(command) => tv.media(command),
        Action::Skip(seconds) => tv.skip(seconds),
    };
    if let Err(e) = sent {
        tracing::warn!("appletv {action:?}: {e}");
    }
}

fn status_of(link: Link) -> Status {
    Status::new(match link {
        Link::Connecting => Health::Connecting,
        Link::Up => Health::Up,
        Link::NotPaired => Health::NotPaired,
        Link::Down => Health::Down,
    })
}

/// What is playing while the box is awake, under the name of the app playing it. The picture travels as a `data:`
/// address: the box hands over the image itself, not somewhere to fetch it.
fn stage_of(s: &TvState) -> Stage {
    let Some(playing) = s.playing.as_ref().filter(|_| s.on() != Some(false)) else { return Stage::default() };
    let app = playing.app.as_deref().map(app_name);
    let media = Media {
        title: playing.title.clone(),
        subtitle: app.clone().unwrap_or_default(),
        paused: playing.paused,
        position: playing.position,
        measured_at: playing.measured_at,
        total: playing.total,
        format: String::new(),
        poster: playing.artwork.as_deref().map(data_address).unwrap_or_default(),
        backdrop: String::new(),
        audio: Vec::new(),
        audio_current: None,
        subtitles: Vec::new(),
        subtitle_current: None,
    };
    Stage { media: Some(media), app: app.map(|name| App { name }), ..Stage::default() }
}

const DATA_PREFIX: &str = "data:image;base64,";

fn data_address(image: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(DATA_PREFIX.len() + image.len().div_ceil(3) * 4);
    out.push_str(DATA_PREFIX);
    for chunk in image.chunks(3) {
        let bits = chunk.iter().fold(0u32, |n, b| (n << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            let symbol = ALPHABET[(bits >> (18 - 6 * i)) as usize & 0x3F] as char;
            out.push(if i <= chunk.len() { symbol } else { '=' });
        }
    }
    out
}

const APPS: &[(&str, &str)] = &[
    ("com.apple.TVWatchList", "Apple TV"),
    ("com.apple.TVMusic", "Music"),
    ("com.apple.TVPhotos", "Photos"),
    ("com.apple.podcasts", "Podcasts"),
    ("com.apple.TVAirPlay", "AirPlay"),
    ("com.netflix.Netflix", "Netflix"),
    ("com.google.ios.youtube", "YouTube"),
    ("com.disney.disneyplus", "Disney+"),
    ("com.amazon.aiv.AIVApp", "Prime Video"),
    ("com.plexapp.plex", "Plex"),
    ("com.spotify.client", "Spotify"),
    ("tv.twitch", "Twitch"),
    ("org.jellyfin.swiftfin", "Jellyfin"),
    ("com.firecore.infuse", "Infuse"),
];

/// An app as a person names it: the known ones by their name, any other by the last part of its identifier.
fn app_name(bundle: &str) -> String {
    if let Some((_, name)) = APPS.iter().find(|(b, _)| *b == bundle) {
        return (*name).to_string();
    }
    let last = bundle.rsplit('.').next().unwrap_or(bundle);
    let mut chars = last.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The Siri Remote's Back is the box's Menu, and its TV button, the way to the home screen, is Home. It has no menu
/// key, so r3cui's Menu is the TV button too. The box has no stop or record.
fn action(key: RemoteKey) -> Option<Action> {
    Some(match key {
        RemoteKey::Up => Action::Press(HidCommand::Up),
        RemoteKey::Down => Action::Press(HidCommand::Down),
        RemoteKey::Left => Action::Press(HidCommand::Left),
        RemoteKey::Right => Action::Press(HidCommand::Right),
        RemoteKey::Select => Action::Press(HidCommand::Select),
        RemoteKey::Back => Action::Press(HidCommand::Menu),
        RemoteKey::Home | RemoteKey::Menu => Action::Press(HidCommand::Home),
        RemoteKey::ChannelUp => Action::Press(HidCommand::ChannelUp),
        RemoteKey::ChannelDown => Action::Press(HidCommand::ChannelDown),
        RemoteKey::PlayPause => Action::Press(HidCommand::PlayPause),
        RemoteKey::Previous => Action::Media(MediaCommand::PreviousTrack),
        RemoteKey::Next => Action::Media(MediaCommand::NextTrack),
        RemoteKey::Stop => Action::Media(MediaCommand::Pause),
        RemoteKey::Record => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeAppleTv, FakePlaying};
    use crate::Attention;
    use r3cui_sdk::testing::until;
    use std::time::Duration;

    async fn shown_code(tv: &FakeAppleTv) -> String {
        tv.code().wait_for(Option::is_some).await.unwrap().clone().unwrap()
    }

    async fn paired() -> (FakeAppleTv, String) {
        let tv = FakeAppleTv::start().await;
        let mut pairing = crate::pair(tv.endpoint(), CLIENT_NAME).await.unwrap();
        let credentials = pairing.finish(&shown_code(&tv).await).await.unwrap();
        (tv, credentials.to_string())
    }

    async fn driver(tv: &FakeAppleTv, credentials: &str) -> AppleTv {
        let d = AppleTv::at(Some(tv.endpoint()), Some(credentials.into()));
        until(&mut d.status(), |s| s.health == Health::Up).await;
        d
    }

    async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..100 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("never happened: {what}");
    }

    #[tokio::test]
    async fn no_address_is_not_set_up_and_no_credentials_is_not_paired() {
        let d = AppleTv::at(None, None);
        assert_eq!(d.status().borrow().health, Health::NotSetUp);
        assert!(d.pair().is_none(), "nothing to pair with");
        let d = AppleTv::at(Some(Endpoint::new("127.0.0.1")), None);
        assert_eq!(d.status().borrow().word(), "Needs pairing");
        assert!(d.pair().is_some());
        let d = AppleTv::at(Some(Endpoint::new("127.0.0.1")), Some("not credentials".into()));
        assert_eq!(d.status().borrow().health, Health::NotPaired);
    }

    #[tokio::test]
    async fn the_setup_is_read_from_its_entry() {
        let entry = r3cui_sdk::testing::entry(&SPEC, &[(field::HOST, "tv.local"), (field::PORT, "49153")]);
        let d = AppleTv::start(&entry);
        assert_eq!(d.endpoint, Some(Endpoint::new("tv.local").with_last_port(Some(49153))));
        let entry = r3cui_sdk::testing::entry(&SPEC, &[(field::HOST, "127.0.0.1:7001")]);
        assert_eq!(AppleTv::start(&entry).endpoint, Some(Endpoint::new("127.0.0.1").with_port(7001)));
    }

    #[tokio::test]
    async fn keys_arrive_mapped() {
        let (tv, credentials) = paired().await;
        let d = driver(&tv, &credentials).await;
        for key in [RemoteKey::Up, RemoteKey::Select, RemoteKey::Back, RemoteKey::Home, RemoteKey::Menu, RemoteKey::Record, RemoteKey::PlayPause, RemoteKey::Next, RemoteKey::Stop] {
            d.remote().unwrap().send(key).unwrap();
        }
        eventually("the keys", || tv.presses().len() == 6 && tv.media().len() == 2).await;
        assert_eq!(tv.presses(), [HidCommand::Up, HidCommand::Select, HidCommand::Menu, HidCommand::Home, HidCommand::Home, HidCommand::PlayPause]);
        assert_eq!(tv.media(), [MediaCommand::NextTrack, MediaCommand::Pause]);
    }

    #[tokio::test]
    async fn power_follows_the_box_and_sleeps_and_wakes_it() {
        let (tv, credentials) = paired().await;
        let d = driver(&tv, &credentials).await;
        let power = d.power("").unwrap();
        let mut view = power.view.clone();
        until(&mut view, |p| *p == Some(Power { on: true })).await;
        power.send(PowerIntent::Set(false));
        until(&mut view, |p| *p == Some(Power { on: false })).await;
        assert_eq!(tv.attention(), Attention::Asleep);
        power.send(PowerIntent::Set(true));
        until(&mut view, |p| *p == Some(Power { on: true })).await;
        tv.set_attention(Attention::Screensaver);
        tv.set_attention(Attention::Asleep);
        until(&mut view, |p| *p == Some(Power { on: false })).await;
        assert_eq!(tv.presses(), [HidCommand::Sleep, HidCommand::Wake]);
    }

    #[test]
    fn apps_are_named_as_people_know_them() {
        assert_eq!(app_name("com.netflix.Netflix"), "Netflix");
        assert_eq!(app_name("com.apple.TVWatchList"), "Apple TV");
        assert_eq!(app_name("com.example.weatherbox"), "Weatherbox");
    }

    #[test]
    fn a_picture_becomes_a_data_address() {
        assert_eq!(data_address(b"Man"), "data:image;base64,TWFu");
        assert_eq!(data_address(b"Ma"), "data:image;base64,TWE=");
        assert_eq!(data_address(b"M"), "data:image;base64,TQ==");
        assert_eq!(data_address(&[0xFB, 0xFF, 0xFE]), "data:image;base64,+//+");
    }

    #[tokio::test]
    async fn the_screen_shows_what_is_playing_while_the_box_is_awake() {
        let (tv, credentials) = paired().await;
        let d = driver(&tv, &credentials).await;
        let mut stage = d.ui().unwrap().view.clone();
        assert_eq!(*stage.borrow(), Stage::default());
        tv.play(FakePlaying { title: "Severance".into(), app: "com.apple.TVWatchList".into(), total_seconds: 3000.0, position_seconds: 60.0, paused: false, artwork: Some(b"Man".to_vec()) });
        until(&mut stage, |s| s.media.is_some()).await;
        let shown = stage.borrow().clone();
        let media = shown.media.unwrap();
        assert_eq!((media.title.as_str(), media.subtitle.as_str(), media.paused, media.total), ("Severance", "Apple TV", false, Duration::from_secs(3000)));
        assert_eq!(media.poster, "data:image;base64,TWFu");
        assert_eq!(shown.app, Some(App { name: "Apple TV".into() }));

        tv.set_paused(true);
        until(&mut stage, |s| s.media.as_ref().is_some_and(|m| m.paused)).await;
        tv.set_attention(Attention::Asleep);
        until(&mut stage, |s| *s == Stage::default()).await;
        tv.set_attention(Attention::Awake);
        until(&mut stage, |s| s.media.is_some()).await;
        tv.stop();
        until(&mut stage, |s| *s == Stage::default()).await;
    }

    #[tokio::test]
    async fn the_screens_play_and_seek_reach_the_box() {
        let (tv, credentials) = paired().await;
        let d = driver(&tv, &credentials).await;
        let ui = d.ui().unwrap();
        ui.send(UiIntent::PlayPause);
        ui.send(UiIntent::Seek(-15));
        ui.send(UiIntent::Shown(true));
        eventually("the screen's commands", || tv.presses() == [HidCommand::PlayPause] && tv.skips() == [-15.0]).await;
    }

    #[tokio::test]
    async fn a_box_that_forgot_us_needs_pairing() {
        let (tv, credentials) = paired().await;
        let d = driver(&tv, &credentials).await;
        tv.forget_clients();
        until(&mut d.status(), |s| s.health == Health::NotPaired).await;
    }

    #[tokio::test]
    async fn pairing_hands_back_what_to_store_and_a_wrong_code_can_be_retyped() {
        let tv = FakeAppleTv::start().await;
        let d = AppleTv::at(Some(tv.endpoint()), None);
        let Ok(mut pairer) = d.pair().unwrap().await else { panic!("pairing starts") };
        let shown = shown_code(&tv).await;
        let wrong = if shown == "0000" { "0001" } else { "0000" };
        assert_eq!(pairer.finish(wrong).await, Err(PairError::WrongCode));
        assert_eq!(pairer.finish("abcd").await, Err(PairError::WrongCode));
        let stored = pairer.finish(&shown_code(&tv).await).await.unwrap();
        assert_eq!(stored.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [field::CREDENTIALS, field::PORT]);
        assert_eq!(stored[1].1, tv.endpoint().port.unwrap().to_string());
        assert_eq!(tv.paired_clients(), 1);

        let d = driver(&tv, &stored[0].1).await;
        d.remote().unwrap().send(RemoteKey::Select).unwrap();
        eventually("a key with the stored credentials", || tv.presses() == [HidCommand::Select]).await;
    }
}
