//! The running connection: connects (and reconnects, backing off), verifies the pairing, opens the TV-remote
//! session as pyatv does, and from then on sends what it is asked to and publishes `TvState`.

use crate::channel::Channel;
use crate::credentials::Credentials;
use crate::endpoint::Endpoint;
use crate::error::{Error, Result};
use crate::opack::Value;
use crate::pairing::dial;
use crate::playing::NowPlaying;
use crate::protocol::{button, event, frame, key, kind, name, request, Attention, HidCommand, MediaCommand, TV_REMOTE_PROTOCOL, TV_REMOTE_SERVICE};
use crate::state::{Link, TvState};
use crate::verify::verify;
use r3cui_sdk::ws::Backoff;
use socket2::{SockRef, TcpKeepalive};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// The TV says nothing while nothing happens, so a vanished one is noticed by TCP itself: probes after this much
/// silence, this far apart, this many unanswered.
const KEEPALIVE_IDLE: Duration = Duration::from_secs(20);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);
const KEEPALIVE_PROBES: u32 = 3;

const CLIENT_MODEL: &str = "iPhone10,6";
const CLIENT_NAME: &str = "r3cui";
const CLIENT_VERSION: &str = "170.18";

#[derive(Debug)]
enum Command {
    Press(HidCommand),
    Media(MediaCommand),
    Skip(i32),
    Launch(String),
}

type Outbox = Arc<Mutex<Option<mpsc::UnboundedSender<Command>>>>;

/// Follows an Apple TV and sends it commands. Cheap to clone; the connection ends when the last clone is dropped.
#[derive(Clone)]
pub struct AppleTvHandle {
    state: watch::Receiver<TvState>,
    outbox: Outbox,
}

/// Starts following the TV on the current tokio runtime. It connects in the background and keeps doing so.
pub fn connect(endpoint: impl Into<Endpoint>, credentials: &Credentials) -> AppleTvHandle {
    let (state_tx, state) = watch::channel(TvState::default());
    let outbox = Outbox::default();
    tokio::spawn(run(endpoint.into(), credentials.clone(), state_tx, outbox.clone()));
    AppleTvHandle { state, outbox }
}

impl AppleTvHandle {
    pub fn state(&self) -> TvState {
        self.state.borrow().clone()
    }

    pub fn watch(&self) -> watch::Receiver<TvState> {
        self.state.clone()
    }

    /// A button, pressed and released.
    pub fn press(&self, button: HidCommand) -> Result<()> {
        self.send(Command::Press(button))
    }

    pub fn media(&self, command: MediaCommand) -> Result<()> {
        self.send(Command::Media(command))
    }

    /// Moves what is playing on by so many seconds, or back.
    pub fn skip(&self, seconds: i32) -> Result<()> {
        self.send(Command::Skip(seconds))
    }

    /// Opens an app by its bundle identifier (`com.netflix.Netflix`), or a URL in whichever app claims it.
    pub fn launch(&self, bundle_id_or_url: &str) -> Result<()> {
        self.send(Command::Launch(bundle_id_or_url.into()))
    }

    fn send(&self, command: Command) -> Result<()> {
        let outbox = self.outbox.lock().unwrap();
        outbox.as_ref().ok_or(Error::NotConnected)?.send(command).map_err(|_| Error::NotConnected)
    }
}

async fn run(mut endpoint: Endpoint, credentials: Credentials, state: watch::Sender<TvState>, outbox: Outbox) {
    let mut backoff = Backoff::new();
    loop {
        backoff.begin_attempt();
        let started = Instant::now();
        let ended = tokio::select! {
            ended = follow(&mut endpoint, &credentials, &state, &outbox) => ended,
            () = state.closed() => return,
        };
        *outbox.lock().unwrap() = None;
        backoff.connection_ended(started.elapsed());
        let link = if matches!(ended, Error::NotPaired) { Link::NotPaired } else { Link::Down };
        tracing::debug!(host = %endpoint.host, "appletv connection ended: {ended}");
        state.send_replace(TvState::down(link));
        tokio::select! {
            () = tokio::time::sleep(backoff.delay()) => {}
            () = state.closed() => return,
        }
    }
}

fn keep_alive(tcp: &TcpStream) {
    let probes = TcpKeepalive::new().with_time(KEEPALIVE_IDLE).with_interval(KEEPALIVE_INTERVAL).with_retries(KEEPALIVE_PROBES);
    if let Err(e) = SockRef::from(tcp).set_tcp_keepalive(&probes) {
        tracing::debug!("appletv: no TCP keepalive: {e}");
    }
}

/// One connection's life; returns why it ended.
async fn follow(endpoint: &mut Endpoint, credentials: &Credentials, state: &watch::Sender<TvState>, outbox: &Outbox) -> Error {
    let (tcp, port) = match dial(endpoint).await {
        Ok(dialled) => dialled,
        Err(e) => return e,
    };
    endpoint.last_port = Some(port);
    keep_alive(&tcp);
    let mut session = Session { channel: Channel::new(tcp), next_xid: u64::from(u16::from_le_bytes(crate::crypto::random())), waiting: HashMap::new(), now_playing: NowPlaying::default(), state };
    let (commands, mut queued) = mpsc::unbounded_channel();
    let result: Result<()> = async {
        verify(&mut session.channel, credentials).await?;
        session.open(credentials).await?;
        state.send_modify(|s| s.link = Link::Up);
        *outbox.lock().unwrap() = Some(commands);
        loop {
            tokio::select! {
                incoming = session.channel.recv() => {
                    let (_, message) = incoming?;
                    session.take(&message);
                }
                Some(command) = queued.recv() => session.perform(command).await?,
            }
        }
    }
    .await;
    result.err().unwrap_or(Error::Closed)
}

struct Session<'a> {
    channel: Channel<TcpStream>,
    next_xid: u64,
    /// Requests not waited for, by transaction: what they asked, to make sense of the answer.
    waiting: HashMap<u64, &'static str>,
    now_playing: NowPlaying,
    state: &'a watch::Sender<TvState>,
}

fn content<const N: usize>(pairs: [(&'static str, Value); N]) -> Value {
    Value::dict(pairs)
}

impl Session<'_> {
    fn xid(&mut self) -> u64 {
        self.next_xid += 1;
        self.next_xid
    }

    /// Sends a request and leaves its answer to `take`.
    async fn ask(&mut self, what: &'static str, content: Value) -> Result<u64> {
        let xid = self.xid();
        self.waiting.insert(xid, what);
        self.channel.send(frame::ENCRYPTED_OPACK, &request(what, content, xid)).await?;
        Ok(xid)
    }

    /// Sends a request and waits for its answer, taking in whatever else arrives meanwhile.
    async fn call(&mut self, what: &'static str, content: Value) -> Result<Value> {
        let xid = self.ask(what, content).await?;
        self.waiting.remove(&xid);
        tokio::time::timeout(REQUEST_TIMEOUT, async {
            loop {
                let (_, message) = self.channel.recv().await?;
                if message.get(key::KIND).and_then(Value::as_u64) == Some(kind::RESPONSE) && message.get(key::XID).and_then(Value::as_u64) == Some(xid) {
                    return match message.get(key::ERROR_MESSAGE).and_then(Value::as_str) {
                        Some(error) => Err(Error::Remote(error.into())),
                        None => Ok(message.get(key::CONTENT).cloned().unwrap_or(Value::Null)),
                    };
                }
                self.take(&message);
            }
        })
        .await
        .map_err(|_| Error::Timeout)?
    }

    async fn tell(&mut self, what: &'static str, content: Value) -> Result<()> {
        let xid = self.xid();
        self.channel.send(frame::ENCRYPTED_OPACK, &event(what, content, xid)).await
    }

    /// The opening pyatv's `CompanionAPI.connect` makes, less the touch and text-input sessions this remote does
    /// not use. A tvOS 26 TV acts on nothing until `TVRCSessionStart`; older ones do not know it and say so.
    async fn open(&mut self, credentials: &Credentials) -> Result<()> {
        let id = String::from_utf8_lossy(&credentials.client_id).replace('-', "");
        let device_id = id.as_bytes().chunks(2).take(6).map(|pair| String::from_utf8_lossy(pair).to_uppercase()).collect::<Vec<_>>().join(":");
        let about = content([
            ("_bf", Value::Int(0)),
            ("_cf", Value::Int(512)),
            ("_clFl", Value::Int(128)),
            // Without an identifier here the TV pushes no power state.
            ("_i", Value::from(id.chars().take(12).collect::<String>())),
            ("_idsID", Value::Data(credentials.client_id.clone())),
            ("_pubID", Value::from(device_id)),
            ("_sf", Value::Int(256)),
            ("_sv", Value::from(CLIENT_VERSION)),
            ("model", Value::from(CLIENT_MODEL)),
            ("name", Value::from(CLIENT_NAME)),
        ]);
        self.call(name::SYSTEM_INFO, about).await?;
        let session_id = u64::from(u32::from_le_bytes(crate::crypto::random()));
        self.call(name::SESSION_START, content([(key::SERVICE_TYPE, Value::from(TV_REMOTE_SERVICE)), (key::SESSION_ID, Value::Int(session_id))])).await?;
        match self.call(name::TV_REMOTE_SESSION_START, content([(key::PROTOCOL_VERSION, Value::from(TV_REMOTE_PROTOCOL))])).await {
            Ok(_) => {}
            Err(e @ (Error::Remote(_) | Error::Timeout)) => tracing::debug!("appletv: no TV remote session: {e}"),
            Err(e) => return Err(e),
        }
        // Some tvOS builds never answer this one, so it is not waited for; the events below tell the same.
        self.ask(name::FETCH_ATTENTION, content([])).await?;
        for wanted in [name::SYSTEM_STATUS, name::TV_SYSTEM_STATUS, name::NOW_PLAYING] {
            self.tell(name::INTEREST, content([(key::REGISTER_EVENTS, Value::Array(vec![Value::from(wanted)]))])).await?;
        }
        // The TV answers this with nothing, and then sends what is playing as an event.
        self.ask(name::FETCH_NOW_PLAYING, content([])).await?;
        Ok(())
    }

    /// Takes in a message that nobody is waiting for: an event (the power state, what is playing), or the answer
    /// to an `ask`.
    fn take(&mut self, message: &Value) {
        let body = message.get(key::CONTENT);
        let attention = || body.and_then(|c| c.get(key::STATE)).and_then(Value::as_u64).and_then(Attention::from_code);
        match message.get(key::KIND).and_then(Value::as_u64) {
            Some(kind::EVENT) => {
                let event = message.get(key::NAME).and_then(Value::as_str).unwrap_or_default();
                if event == name::SYSTEM_STATUS || event == name::TV_SYSTEM_STATUS {
                    self.set_attention(attention());
                } else if event == name::NOW_PLAYING {
                    self.set_playing(body.and_then(|c| c.get(key::NOW_PLAYING_INFO)).and_then(Value::as_data));
                }
            }
            Some(kind::RESPONSE) => {
                let Some(asked) = message.get(key::XID).and_then(Value::as_u64).and_then(|xid| self.waiting.remove(&xid)) else { return };
                if let Some(error) = message.get(key::ERROR_MESSAGE).and_then(Value::as_str) {
                    tracing::debug!("appletv: {asked} failed: {error}");
                } else if asked == name::FETCH_ATTENTION {
                    self.set_attention(attention());
                }
            }
            _ => {}
        }
    }

    fn set_attention(&self, attention: Option<Attention>) {
        if attention.is_some() {
            self.state.send_if_modified(|s| std::mem::replace(&mut s.attention, attention) != attention);
        }
    }

    fn set_playing(&mut self, archive: Option<&[u8]>) {
        let Some(archive) = archive else { return };
        match self.now_playing.apply(archive, Instant::now(), SystemTime::now()) {
            Ok(()) => {
                let playing = self.now_playing.playing();
                self.state.send_if_modified(|s| std::mem::replace(&mut s.playing, playing.clone()) != playing);
            }
            Err(e) => tracing::debug!("appletv: what is playing could not be read: {e}"),
        }
    }

    async fn perform(&mut self, command: Command) -> Result<()> {
        match command {
            Command::Press(hid) => {
                // Sleep and wake are not held: pyatv sends only their release, and so does this.
                let states: &[u64] = if matches!(hid, HidCommand::Sleep | HidCommand::Wake) { &[button::UP] } else { &[button::DOWN, button::UP] };
                for &state in states {
                    self.ask(name::HID, content([(key::BUTTON_STATE, Value::Int(state)), (key::HID_COMMAND, Value::Int(hid.code()))])).await?;
                }
            }
            Command::Media(media) => {
                self.ask(name::MEDIA, content([(key::MEDIA_COMMAND, Value::Int(media.code()))])).await?;
            }
            Command::Skip(seconds) => {
                self.ask(name::MEDIA, content([(key::MEDIA_COMMAND, Value::Int(MediaCommand::SkipBy.code())), (key::SKIP_SECONDS, Value::Float(f64::from(seconds)))])).await?;
            }
            Command::Launch(target) => {
                let by = if target.contains("://") { key::URL } else { key::BUNDLE_ID };
                self.ask(name::LAUNCH_APP, content([(by, Value::from(target))])).await?;
            }
        }
        Ok(())
    }
}
