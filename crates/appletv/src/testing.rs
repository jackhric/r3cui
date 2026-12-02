//! `FakeAppleTv`: an Apple TV for tests and the desktop app. It is the TV's side of everything the client does:
//! it shows a code and runs pair-setup, keeps who has paired, verifies them on every connection, and then serves
//! the encrypted session, recording what it is sent and pushing its power state.
//!
//! It is strict where a tvOS 26 TV is: nothing is acted on, and its power state is not told, until the client has
//! opened the TV-remote session. Its handshakes are checked against pyatv, both ways (docs/appletv-client.md).

use crate::channel::Channel;
use crate::crypto::{self, random, Exchange, Identity, Key};
use crate::endpoint::Endpoint;
use crate::error::{Error, Result};
use crate::hap::{self, derive, need, open_tlv, seal_tlv, step};
use crate::opack::{self, Value};
use crate::playing::{apple_time, archive};
use crate::protocol::{button, event, failure, frame, key, kind, name, response, Attention, HidCommand, MediaCommand, PASSWORD_TYPE_PIN};
use crate::srp;
use crate::tlv8::{error, tag, Tlv};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

pub const FAKE_TV_ID: &str = "FA4E0000-0000-4000-8000-00000000A77F";
pub const FAKE_APPS: &[(&str, &str)] = &[("com.apple.TVMovies", "Movies"), ("com.fake.player", "Fake Player")];
/// Sessions this crate's client never opens but pyatv's does, and closes: a TV answers each with nothing to say.
const ACKNOWLEDGED: &[&str] = &["_touchStart", "_touchStop", "_tiStart", "_tiStop", "_sessionStop"];
const NO_HANDLER: &str = "No request handler";
const FAKE_SESSION_ID: u64 = 5555;
const EVENT_BACKLOG: usize = 16;
const SALT_LEN: usize = 16;

pub struct FakeOptions {
    pub addr: String,
    /// Off, it is a TV from before tvOS 26: it does not know `TVRCSessionStart` and needs no such session.
    pub remote_session: bool,
}

impl Default for FakeOptions {
    fn default() -> Self {
        Self { addr: "127.0.0.1:0".into(), remote_session: true }
    }
}

/// What the fake TV is asked to play.
#[derive(Clone, Debug, PartialEq)]
pub struct FakePlaying {
    pub title: String,
    /// The bundle identifier of the app playing it.
    pub app: String,
    pub total_seconds: f64,
    pub position_seconds: f64,
    pub paused: bool,
    pub artwork: Option<Vec<u8>>,
}

const STATE_PLAYING: i64 = 1;
const STATE_PAUSED: i64 = 2;
const STATE_STOPPED: i64 = 3;

fn state_of(paused: bool) -> (Option<i64>, Option<f64>) {
    if paused {
        (Some(STATE_PAUSED), Some(0.0))
    } else {
        (Some(STATE_PLAYING), Some(1.0))
    }
}

impl FakePlaying {
    /// The whole item, as a TV archives it when it starts or changes.
    fn archive(&self) -> Vec<u8> {
        let (state, rate) = state_of(self.paused);
        let metadata = (self.title.as_str(), self.app.as_str(), self.total_seconds, self.position_seconds, apple_time(std::time::SystemTime::now()));
        archive(state, rate, Some(metadata), self.artwork.as_deref())
    }
}

#[derive(Clone)]
enum Push {
    Attention(Attention),
    /// A now-playing event's archive.
    Playing(Arc<Vec<u8>>),
    Kick,
}

struct Shared {
    seed: [u8; 32],
    remote_session: bool,
    /// Who has paired: their pairing identifier and long-term public key.
    paired: Mutex<HashMap<Vec<u8>, Vec<u8>>>,
    names: Mutex<Vec<String>>,
    code: watch::Sender<Option<String>>,
    presses: Mutex<Vec<HidCommand>>,
    media: Mutex<Vec<MediaCommand>>,
    launches: Mutex<Vec<String>>,
    skips: Mutex<Vec<f64>>,
    playing: Mutex<Option<FakePlaying>>,
    attention: Mutex<Attention>,
    accepted: AtomicUsize,
    push: broadcast::Sender<Push>,
}

pub struct FakeAppleTv {
    endpoint: Endpoint,
    shared: Arc<Shared>,
    task: JoinHandle<()>,
}

impl FakeAppleTv {
    pub async fn start() -> Self {
        Self::start_with(FakeOptions::default()).await
    }

    pub async fn start_with(options: FakeOptions) -> Self {
        let shared = Arc::new(Shared {
            seed: random(),
            remote_session: options.remote_session,
            paired: Mutex::default(),
            names: Mutex::default(),
            code: watch::channel(None).0,
            presses: Mutex::default(),
            media: Mutex::default(),
            launches: Mutex::default(),
            skips: Mutex::default(),
            playing: Mutex::default(),
            attention: Mutex::new(Attention::Awake),
            accepted: AtomicUsize::new(0),
            push: broadcast::channel(EVENT_BACKLOG).0,
        });
        let listener = TcpListener::bind(&options.addr).await.expect("bind the fake Apple TV's port");
        let endpoint = Endpoint::new("127.0.0.1").with_port(listener.local_addr().unwrap().port());
        let task = tokio::spawn(accept(listener, shared.clone()));
        Self { endpoint, shared, task }
    }

    pub fn endpoint(&self) -> Endpoint {
        self.endpoint.clone()
    }

    /// The code the TV is showing, while a client is pairing.
    pub fn code(&self) -> watch::Receiver<Option<String>> {
        self.shared.code.subscribe()
    }

    /// The buttons pressed and released, in order.
    pub fn presses(&self) -> Vec<HidCommand> {
        self.shared.presses.lock().unwrap().clone()
    }

    pub fn media(&self) -> Vec<MediaCommand> {
        self.shared.media.lock().unwrap().clone()
    }

    pub fn launches(&self) -> Vec<String> {
        self.shared.launches.lock().unwrap().clone()
    }

    /// The skips asked for, in seconds.
    pub fn skips(&self) -> Vec<f64> {
        self.shared.skips.lock().unwrap().clone()
    }

    /// Starts an item, or replaces the one playing: clients hear all of it.
    pub fn play(&self, item: FakePlaying) {
        let event = item.archive();
        *self.shared.playing.lock().unwrap() = Some(item);
        let _ = self.shared.push.send(Push::Playing(Arc::new(event)));
    }

    /// Pauses or resumes what is playing: clients hear only the new state.
    pub fn set_paused(&self, paused: bool) {
        if let Some(item) = self.shared.playing.lock().unwrap().as_mut() {
            item.paused = paused;
        }
        let (state, rate) = state_of(paused);
        let _ = self.shared.push.send(Push::Playing(Arc::new(archive(state, rate, None, None))));
    }

    pub fn stop(&self) {
        *self.shared.playing.lock().unwrap() = None;
        let _ = self.shared.push.send(Push::Playing(Arc::new(archive(Some(STATE_STOPPED), Some(0.0), None, None))));
    }

    /// Connections that got past pair-verify.
    pub fn accepted(&self) -> usize {
        self.shared.accepted.load(Ordering::SeqCst)
    }

    pub fn paired_clients(&self) -> usize {
        self.shared.paired.lock().unwrap().len()
    }

    /// What the paired remotes called themselves.
    pub fn paired_names(&self) -> Vec<String> {
        self.shared.names.lock().unwrap().clone()
    }

    pub fn forget_clients(&self) {
        self.shared.paired.lock().unwrap().clear();
        self.kick();
    }

    pub fn attention(&self) -> Attention {
        *self.shared.attention.lock().unwrap()
    }

    pub fn set_attention(&self, attention: Attention) {
        self.shared.set_attention(attention);
    }

    /// Hangs up on every connected client.
    pub fn kick(&self) {
        let _ = self.shared.push.send(Push::Kick);
    }
}

impl Drop for FakeAppleTv {
    fn drop(&mut self) {
        self.task.abort();
        let _ = self.shared.push.send(Push::Kick);
    }
}

impl Shared {
    fn identity(&self) -> Identity {
        Identity::from_seed(&self.seed).expect("the fake TV's key")
    }

    fn set_attention(&self, attention: Attention) {
        *self.attention.lock().unwrap() = attention;
        let _ = self.push.send(Push::Attention(attention));
    }
}

async fn accept(listener: TcpListener, shared: Arc<Shared>) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else { return };
        let shared = shared.clone();
        tokio::spawn(async move {
            let mut client = Client { channel: Channel::new(tcp), shared: &shared, setup: None, setup_key: None, verifying: None, verified: false, remote_session: !shared.remote_session, interests: HashSet::new(), held: HashSet::new(), sent: 0 };
            if let Err(e) = client.serve().await {
                tracing::debug!("fake Apple TV: client gone: {e}");
            }
        });
    }
}

struct Verifying {
    shared_secret: Vec<u8>,
    verify_key: Key,
    client_public: Vec<u8>,
    tv_public: Vec<u8>,
}

struct Client<'a> {
    channel: Channel<TcpStream>,
    shared: &'a Shared,
    setup: Option<srp::Server>,
    /// The SRP key, once the code has been proved.
    setup_key: Option<Vec<u8>>,
    verifying: Option<Verifying>,
    verified: bool,
    remote_session: bool,
    interests: HashSet<String>,
    held: HashSet<HidCommand>,
    sent: u64,
}

fn refusal(state: u8) -> Tlv {
    Tlv::new().with(tag::STATE, [state]).with(tag::ERROR, [error::AUTHENTICATION])
}

impl Client<'_> {
    async fn serve(&mut self) -> Result<()> {
        let mut pushes = self.shared.push.subscribe();
        loop {
            tokio::select! {
                incoming = self.channel.recv() => {
                    let (frame_type, message) = incoming?;
                    match frame_type {
                        frame::PAIR_SETUP_START | frame::PAIR_SETUP_NEXT => self.setup(&message).await?,
                        frame::PAIR_VERIFY_START | frame::PAIR_VERIFY_NEXT => self.verify(&message).await?,
                        frame::ENCRYPTED_OPACK if self.verified => self.handle(&message).await?,
                        _ => return Err(Error::Unexpected("a frame the fake TV has no use for")),
                    }
                }
                push = pushes.recv() => match push {
                    Ok(Push::Attention(attention)) if self.verified => self.tell_attention(attention).await?,
                    Ok(Push::Playing(event)) if self.verified => self.tell_playing(&event).await?,
                    Ok(Push::Kick) | Err(broadcast::error::RecvError::Closed) => return Ok(()),
                    _ => {}
                },
            }
        }
    }

    async fn setup(&mut self, message: &Value) -> Result<()> {
        let tlv = Tlv::decode(message.get(key::PAIRING_DATA).and_then(Value::as_data).unwrap_or_default());
        let reply = match need(&tlv, tag::STATE, "a pairing step without its number")? {
            [1] => {
                let pin = format!("{:04}", u16::from_le_bytes(random()) % 10_000);
                let mut salt: [u8; SALT_LEN] = random();
                // pyatv reads the salt as a number, so one starting with a zero byte would not survive it.
                salt[0] |= 0x80;
                let server = srp::Server::new(&pin, &salt);
                let offer = Tlv::new().with(tag::STATE, [2]).with(tag::SALT, salt).with(tag::PUBLIC_KEY, server.public());
                self.setup = Some(server);
                self.setup_key = None;
                self.shared.code.send_replace(Some(pin));
                step(offer, [(key::PASSWORD_TYPE, Value::Int(PASSWORD_TYPE_PIN))])
            }
            [3] => {
                let server = self.setup.as_ref().ok_or(Error::Unexpected("a proof before the offer"))?;
                let agreed = server.agree(need(&tlv, tag::PUBLIC_KEY, "a proof without a key")?);
                if tlv.get(tag::PROOF) == Some(agreed.client_proof.as_slice()) {
                    self.setup_key = Some(agreed.key);
                    step(Tlv::new().with(tag::STATE, [4]).with(tag::PROOF, agreed.server_proof), [])
                } else {
                    self.setup = None;
                    self.shared.code.send_replace(None);
                    step(refusal(4), [])
                }
            }
            [5] => match self.exchange_keys(&tlv) {
                Ok(sealed) => {
                    self.shared.code.send_replace(None);
                    step(Tlv::new().with(tag::STATE, [6]).with(tag::ENCRYPTED_DATA, sealed), [])
                }
                Err(_) => step(refusal(6), []),
            },
            _ => return Err(Error::Unexpected("an unknown pairing step")),
        };
        self.channel.send(frame::PAIR_SETUP_NEXT, &reply).await
    }

    /// M5 and M6: takes the client's long-term key, checks its signature, and answers with the TV's.
    fn exchange_keys(&mut self, tlv: &Tlv) -> Result<Vec<u8>> {
        let srp_key = self.setup_key.take().ok_or(Error::Unexpected("keys before the proof"))?;
        let setup_key = derive(hap::SETUP_ENCRYPT, &srp_key);
        let theirs = open_tlv(&setup_key, hap::SETUP_M5, need(tlv, tag::ENCRYPTED_DATA, "a key step without data")?)?;
        let (client_id, client_key) = (need(&theirs, tag::IDENTIFIER, "no identifier")?, need(&theirs, tag::PUBLIC_KEY, "no public key")?);
        let signed = crypto::verify(client_key, &[&derive(hap::SETUP_CONTROLLER_SIGN, &srp_key), client_id, client_key], need(&theirs, tag::SIGNATURE, "no signature")?);
        if !signed {
            return Err(Error::Crypto("the client's pairing signature does not verify"));
        }
        self.shared.paired.lock().unwrap().insert(client_id.to_vec(), client_key.to_vec());
        let named = theirs.get(tag::NAME).and_then(|about| opack::unpack(about).ok()).and_then(|about| about.get("name").and_then(Value::as_str).map(String::from));
        self.shared.names.lock().unwrap().extend(named);

        let identity = self.shared.identity();
        let signature = identity.sign(&[&derive(hap::SETUP_ACCESSORY_SIGN, &srp_key), FAKE_TV_ID.as_bytes(), &identity.public()]);
        let ours = Tlv::new().with(tag::IDENTIFIER, FAKE_TV_ID).with(tag::PUBLIC_KEY, identity.public()).with(tag::SIGNATURE, signature);
        Ok(seal_tlv(&setup_key, hap::SETUP_M6, &ours))
    }

    async fn verify(&mut self, message: &Value) -> Result<()> {
        let tlv = Tlv::decode(message.get(key::PAIRING_DATA).and_then(Value::as_data).unwrap_or_default());
        match need(&tlv, tag::STATE, "a verify step without its number")? {
            [1] => {
                let client_public = need(&tlv, tag::PUBLIC_KEY, "a verify step without a key")?.to_vec();
                let ours = Exchange::new();
                let tv_public = ours.public.clone();
                let shared_secret = ours.agree(&client_public)?;
                let verify_key = derive(hap::VERIFY_ENCRYPT, &shared_secret);
                let signature = self.shared.identity().sign(&[&tv_public, FAKE_TV_ID.as_bytes(), &client_public]);
                let sealed = seal_tlv(&verify_key, hap::VERIFY_M2, &Tlv::new().with(tag::IDENTIFIER, FAKE_TV_ID).with(tag::SIGNATURE, signature));
                let reply = Tlv::new().with(tag::STATE, [2]).with(tag::PUBLIC_KEY, tv_public.clone()).with(tag::ENCRYPTED_DATA, sealed);
                self.verifying = Some(Verifying { shared_secret, verify_key, client_public, tv_public });
                self.channel.send(frame::PAIR_VERIFY_NEXT, &step(reply, [])).await
            }
            [3] => {
                let v = self.verifying.take().ok_or(Error::Unexpected("a verify proof before its start"))?;
                let known = open_tlv(&v.verify_key, hap::VERIFY_M3, tlv.get(tag::ENCRYPTED_DATA).unwrap_or_default()).is_ok_and(|theirs| {
                    let (id, signature) = (theirs.get(tag::IDENTIFIER).unwrap_or_default(), theirs.get(tag::SIGNATURE).unwrap_or_default());
                    self.shared.paired.lock().unwrap().get(id).is_some_and(|public| crypto::verify(public, &[&v.client_public, id, &v.tv_public], signature))
                });
                if !known {
                    self.channel.send(frame::PAIR_VERIFY_NEXT, &step(refusal(4), [])).await?;
                    return Err(Error::NotPaired);
                }
                self.channel.send(frame::PAIR_VERIFY_NEXT, &step(Tlv::new().with(tag::STATE, [4]), [])).await?;
                self.channel.encrypt(derive(hap::SESSION_FROM_TV, &v.shared_secret), derive(hap::SESSION_FROM_CLIENT, &v.shared_secret));
                self.verified = true;
                self.shared.accepted.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
            _ => Err(Error::Unexpected("an unknown verify step")),
        }
    }

    async fn tell_attention(&mut self, attention: Attention) -> Result<()> {
        let Some(status) = [name::SYSTEM_STATUS, name::TV_SYSTEM_STATUS].into_iter().find(|s| self.interests.contains(*s)) else { return Ok(()) };
        if !self.remote_session {
            return Ok(());
        }
        self.sent += 1;
        let state = Value::dict([(key::STATE, Value::Int(attention.code()))]);
        self.channel.send(frame::ENCRYPTED_OPACK, &event(status, state, self.sent)).await
    }

    async fn tell_playing(&mut self, event: &[u8]) -> Result<()> {
        if !self.remote_session || !self.interests.contains(name::NOW_PLAYING) {
            return Ok(());
        }
        self.sent += 1;
        let info = Value::dict([(key::NOW_PLAYING_INFO, Value::Data(event.to_vec()))]);
        self.channel.send(frame::ENCRYPTED_OPACK, &crate::protocol::event(name::NOW_PLAYING, info, self.sent)).await
    }

    async fn handle(&mut self, message: &Value) -> Result<()> {
        let empty = Value::Dict(Vec::new());
        let body = message.get(key::CONTENT).unwrap_or(&empty);
        let number = |k: &str| body.get(k).and_then(Value::as_u64);
        let what = message.get(key::NAME).and_then(Value::as_str).unwrap_or_default();
        if message.get(key::KIND).and_then(Value::as_u64) == Some(kind::EVENT) {
            if what == name::INTEREST {
                if let Some(Value::Array(events)) = body.get(key::REGISTER_EVENTS) {
                    self.interests.extend(events.iter().filter_map(Value::as_str).map(String::from));
                }
            }
            return Ok(());
        }
        let reply = match what {
            name::SYSTEM_INFO => response(message, empty.clone()),
            other if ACKNOWLEDGED.contains(&other) => response(message, empty.clone()),
            name::SESSION_START => response(message, Value::dict([(key::SESSION_ID, Value::Int(FAKE_SESSION_ID))])),
            name::TV_REMOTE_SESSION_START if self.shared.remote_session => {
                self.remote_session = true;
                response(message, body.clone())
            }
            // A TV without the session open stays silent rather than say no.
            name::FETCH_ATTENTION if !self.remote_session => return Ok(()),
            name::FETCH_ATTENTION => response(message, Value::dict([(key::STATE, Value::Int(self.shared.attention.lock().unwrap().code()))])),
            name::FETCH_NOW_PLAYING if !self.remote_session => return Ok(()),
            name::FETCH_NOW_PLAYING => {
                self.channel.send(frame::ENCRYPTED_OPACK, &response(message, empty.clone())).await?;
                let current = self.shared.playing.lock().unwrap().as_ref().map(FakePlaying::archive);
                if let Some(event) = current {
                    self.tell_playing(&event).await?;
                }
                return Ok(());
            }
            name::FETCH_APPS => response(message, Value::Dict(FAKE_APPS.iter().map(|(id, app)| (Value::from(*id), Value::from(*app))).collect())),
            name::HID => {
                if let (true, Some(hid), Some(state)) = (self.remote_session, number(key::HID_COMMAND).and_then(HidCommand::from_code), number(key::BUTTON_STATE)) {
                    self.button(hid, state);
                }
                response(message, empty.clone())
            }
            name::MEDIA => {
                match (self.remote_session, number(key::MEDIA_COMMAND).and_then(MediaCommand::from_code)) {
                    (true, Some(MediaCommand::SkipBy)) => {
                        let by = match body.get(key::SKIP_SECONDS) {
                            Some(Value::Float(seconds)) => *seconds,
                            _ => 0.0,
                        };
                        self.shared.skips.lock().unwrap().push(by);
                    }
                    (true, Some(media)) => self.shared.media.lock().unwrap().push(media),
                    _ => {}
                }
                response(message, empty.clone())
            }
            name::LAUNCH_APP => {
                let target = body.get(key::BUNDLE_ID).or(body.get(key::URL)).and_then(Value::as_str);
                self.shared.launches.lock().unwrap().extend(target.filter(|_| self.remote_session).map(String::from));
                response(message, empty.clone())
            }
            _ => failure(message, NO_HANDLER),
        };
        self.channel.send(frame::ENCRYPTED_OPACK, &reply).await
    }

    /// A press counts when the button comes up after going down. Sleep and wake act on the release alone, which
    /// is all pyatv sends of them.
    fn button(&mut self, hid: HidCommand, state: u64) {
        let power = match hid {
            HidCommand::Sleep => Some(Attention::Asleep),
            HidCommand::Wake => Some(Attention::Awake),
            _ => None,
        };
        if state == button::DOWN {
            self.held.insert(hid);
        } else if state == button::UP && (self.held.remove(&hid) || power.is_some()) {
            self.shared.presses.lock().unwrap().push(hid);
            if let Some(attention) = power {
                self.shared.set_attention(attention);
            }
        }
    }
}
