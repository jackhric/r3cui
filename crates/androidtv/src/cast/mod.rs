//! What the box is playing, read from its Cast receiver (port 8009): the same box answers the Remote protocol for
//! keys and Cast for media. The Remote protocol says nothing of what is playing, so this is the only word on it
//! without installing anything, and it is a partial one: a receiver reports what was cast to it and what apps
//! built for Cast choose to tell, not every app's playback. Nothing here is needed for the rest to work.
//!
//! A sender needs no pairing. The flow is pychromecast's: open the platform channel (`receiver-0`), ask for the
//! receiver's status, and when the app in front speaks the media namespace, open its own channel and ask for the
//! media status; both statuses then arrive unasked as they change.

mod channel;
pub mod protocol;

use crate::endpoint::Endpoint;
use crate::error::{Error, Result};
use channel::CastChannel;
use protocol::{key, kind, namespace, player, CastMessage, RECEIVER, SENDER};
use r3cui_sdk::ws::tls::{provider, AcceptAnyServer};
use r3cui_sdk::ws::Backoff;
use rustls::pki_types::ServerName;
use rustls::ClientConfig;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;

/// The channel, for the fake TV to serve the other side of.
#[cfg(feature = "testing")]
pub(crate) type CastChannelOf<S> = CastChannel<S>;

#[cfg(feature = "testing")]
pub(crate) fn testing_channel<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(stream: S) -> CastChannel<S> {
    CastChannel::new(stream)
}

pub const CAST_PORT: u16 = 8009;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// pychromecast pings after 10 s of silence; half that keeps a receiver from ever waiting on us.
const PING_EVERY: Duration = Duration::from_secs(5);
/// With our pings answered, this long without a word means the receiver is gone.
const IDLE: Duration = Duration::from_secs(16);

/// What is playing, as the receiver last told it.
#[derive(Clone, Debug, PartialEq)]
pub struct CastMedia {
    pub title: String,
    /// The line under it: its subtitle, artist or series, or else the app playing it.
    pub subtitle: String,
    pub paused: bool,
    /// Where it was at `measured_at`; it runs on from there unless paused.
    pub position: Duration,
    pub measured_at: Instant,
    /// Zero for a live stream.
    pub total: Duration,
    /// Where its picture is, when it has one.
    pub image: String,
}

enum Command {
    SeekBy(i32),
}

/// Follows a receiver while it is wanted. Cheap to clone; the following ends when the last clone is dropped.
#[derive(Clone)]
pub struct CastHandle {
    media: watch::Receiver<Option<CastMedia>>,
    wanted: Arc<watch::Sender<bool>>,
    commands: mpsc::UnboundedSender<Command>,
}

/// Starts on the current tokio runtime, idle: it connects only while `set_wanted(true)`.
pub fn follow(endpoint: impl Into<Endpoint>) -> CastHandle {
    let (media_tx, media) = watch::channel(None);
    let (wanted, is_wanted) = watch::channel(false);
    let (commands, queued) = mpsc::unbounded_channel();
    tokio::spawn(run(endpoint.into(), media_tx, is_wanted, queued));
    CastHandle { media, wanted: Arc::new(wanted), commands }
}

impl CastHandle {
    pub fn media(&self) -> Option<CastMedia> {
        self.media.borrow().clone()
    }

    pub fn watch(&self) -> watch::Receiver<Option<CastMedia>> {
        self.media.clone()
    }

    /// Whether anyone is looking: unwanted, the connection is closed and nothing is known.
    pub fn set_wanted(&self, wanted: bool) {
        self.wanted.send_if_modified(|w| std::mem::replace(w, wanted) != wanted);
    }

    /// Moves what is playing on by so many seconds, or back. Nothing happens when nothing is known to play.
    pub fn seek_by(&self, seconds: i32) {
        let _ = self.commands.send(Command::SeekBy(seconds));
    }
}

async fn run(endpoint: Endpoint, media: watch::Sender<Option<CastMedia>>, mut wanted: watch::Receiver<bool>, mut commands: mpsc::UnboundedReceiver<Command>) {
    let mut backoff = Backoff::new();
    loop {
        if wanted.wait_for(|w| *w).await.is_err() {
            return;
        }
        backoff.begin_attempt();
        let started = Instant::now();
        let ended = tokio::select! {
            ended = session(&endpoint, &media, &mut commands) => Some(ended),
            _ = wanted.wait_for(|w| !*w) => None,
            () = media.closed() => return,
        };
        media.send_if_modified(|m| m.take().is_some());
        let Some(ended) = ended else { continue };
        backoff.connection_ended(started.elapsed());
        tracing::debug!(host = %endpoint.host, "androidtv cast connection ended: {ended}");
        tokio::select! {
            () = tokio::time::sleep(backoff.delay()) => {}
            _ = wanted.wait_for(|w| !*w) => {}
            () = media.closed() => return,
        }
    }
}

async fn dial(endpoint: &Endpoint) -> Result<TlsStream<TcpStream>> {
    let provider = provider();
    // No certificate of ours, and no check of the receiver's: a sender does not authenticate, and verifying a
    // device certificate chain is for senders that will only talk to genuine receivers.
    let config = ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions()?.dangerous().with_custom_certificate_verifier(Arc::new(AcceptAnyServer(provider))).with_no_client_auth();
    let name = ServerName::try_from(endpoint.host.clone()).map_err(|e| Error::Certificate(e.to_string()))?;
    let connecting = async {
        let tcp = TcpStream::connect((endpoint.host.as_str(), endpoint.cast_port)).await?;
        tcp.set_nodelay(true)?;
        Ok::<_, Error>(TlsConnector::from(Arc::new(config)).connect(name, tcp).await?)
    };
    tokio::time::timeout(CONNECT_TIMEOUT, connecting).await.map_err(|_| Error::Timeout)?
}

/// One connection's life; returns why it ended.
async fn session(endpoint: &Endpoint, media: &watch::Sender<Option<CastMedia>>, commands: &mut mpsc::UnboundedReceiver<Command>) -> Error {
    let stream = match dial(endpoint).await {
        Ok(stream) => stream,
        Err(e) => return e,
    };
    let mut receiver = Receiver { channel: CastChannel::new(stream), request: 0, app: None, playing: None, media };
    let result: Result<()> = async {
        receiver.say(RECEIVER, namespace::CONNECTION, connect()).await?;
        receiver.ask(RECEIVER, namespace::RECEIVER, kind::GET_STATUS).await?;
        let mut ping = tokio::time::interval(PING_EVERY);
        loop {
            tokio::select! {
                incoming = tokio::time::timeout(IDLE, receiver.channel.recv()) => receiver.take(incoming.map_err(|_| Error::Timeout)??).await?,
                _ = ping.tick() => receiver.say(RECEIVER, namespace::HEARTBEAT, json!({ key::TYPE: kind::PING })).await?,
                Some(command) = commands.recv() => receiver.perform(command).await?,
            }
        }
    }
    .await;
    result.err().unwrap_or(Error::Closed)
}

/// What a sender says of itself when it opens a channel. The values are the ones pychromecast sends.
fn connect() -> Value {
    json!({
        key::TYPE: kind::CONNECT,
        "origin": {},
        "userAgent": "r3cui",
        "senderInfo": { "sdkType": 2, "version": "15.605.1.3", "browserVersion": "44.0.2403.30", "platform": 4, "systemVersion": "Macintosh; Intel Mac OS X10_10_3", "connectionType": 1 },
    })
}

/// The app in front, once it is known to speak of media.
struct App {
    transport: String,
    name: String,
}

/// The item whose metadata we hold: later statuses for the same session leave the metadata out.
struct Item {
    session: i64,
    title: String,
    subtitle: String,
    total: Duration,
    image: String,
}

struct Receiver<'a> {
    channel: CastChannel<TlsStream<TcpStream>>,
    request: i64,
    app: Option<App>,
    playing: Option<Item>,
    media: &'a watch::Sender<Option<CastMedia>>,
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_string()
}

fn seconds(value: &Value) -> Duration {
    value.as_f64().filter(|s| s.is_finite()).and_then(|s| Duration::try_from_secs_f64(s).ok()).unwrap_or_default()
}

impl Receiver<'_> {
    async fn say(&mut self, to: &str, namespace: &str, payload: Value) -> Result<()> {
        self.channel.send(&CastMessage::json(SENDER, to, namespace, &payload)).await
    }

    async fn ask(&mut self, to: &str, namespace: &str, what: &str) -> Result<()> {
        self.request += 1;
        self.say(to, namespace, json!({ key::TYPE: what, key::REQUEST_ID: self.request })).await
    }

    fn nothing_plays(&mut self) {
        self.playing = None;
        self.media.send_if_modified(|m| m.take().is_some());
    }

    async fn take(&mut self, message: CastMessage) -> Result<()> {
        let payload = message.payload();
        match (message.namespace.as_str(), payload[key::TYPE].as_str().unwrap_or_default()) {
            (namespace::HEARTBEAT, kind::PING) => self.say(RECEIVER, namespace::HEARTBEAT, json!({ key::TYPE: kind::PONG })).await?,
            (namespace::RECEIVER, kind::RECEIVER_STATUS) => self.receiver_status(&payload[key::STATUS]).await?,
            (namespace::MEDIA, kind::MEDIA_STATUS) => self.media_status(&payload[key::STATUS]).await?,
            // The app closed our channel to it: it has ended, and the receiver's status will say what follows.
            (namespace::CONNECTION, kind::CLOSE) if self.app.as_ref().is_some_and(|app| app.transport == message.source_id) => {
                self.app = None;
                self.nothing_plays();
                self.ask(RECEIVER, namespace::RECEIVER, kind::GET_STATUS).await?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Follows the app in front: a new one that speaks of media gets a channel and is asked what it plays.
    async fn receiver_status(&mut self, status: &Value) -> Result<()> {
        let front = status[key::APPLICATIONS].as_array().and_then(|apps| apps.first());
        let speaks_media = |app: &&Value| app[key::NAMESPACES].as_array().is_some_and(|all| all.iter().any(|n| n[key::NAME] == namespace::MEDIA));
        let Some(app) = front.filter(speaks_media).filter(|app| app[key::TRANSPORT_ID].is_string()) else {
            self.app = None;
            self.nothing_plays();
            return Ok(());
        };
        let transport = text(app, key::TRANSPORT_ID);
        if self.app.as_ref().is_some_and(|known| known.transport == transport) {
            return Ok(());
        }
        self.nothing_plays();
        self.say(&transport, namespace::CONNECTION, connect()).await?;
        self.ask(&transport, namespace::MEDIA, kind::GET_STATUS).await?;
        self.app = Some(App { transport, name: text(app, key::DISPLAY_NAME) });
        Ok(())
    }

    async fn media_status(&mut self, statuses: &Value) -> Result<()> {
        let Some(status) = statuses.as_array().and_then(|all| all.first()).filter(|s| s[key::PLAYER_STATE] != player::IDLE) else {
            self.nothing_plays();
            return Ok(());
        };
        let session = status[key::MEDIA_SESSION_ID].as_i64().unwrap_or_default();
        let app_name = self.app.as_ref().map(|app| app.name.clone()).unwrap_or_default();
        if let Some(media) = status.get(key::MEDIA).filter(|m| m.is_object()) {
            let metadata = &media[key::METADATA];
            let under = [key::SUBTITLE, key::ARTIST, key::SERIES_TITLE].iter().map(|k| text(metadata, k)).find(|line| !line.is_empty()).unwrap_or(app_name);
            let image = metadata[key::IMAGES].as_array().and_then(|images| images.first()).map(|first| text(first, key::URL)).unwrap_or_default();
            self.playing = Some(Item { session, title: text(metadata, key::TITLE), subtitle: under, total: seconds(&media[key::DURATION]), image });
        } else if self.playing.as_ref().is_none_or(|item| item.session != session) {
            // A status for an item we never saw whole: ask for all of it.
            self.playing = None;
            if let Some(transport) = self.app.as_ref().map(|app| app.transport.clone()) {
                self.ask(&transport, namespace::MEDIA, kind::GET_STATUS).await?;
            }
        }
        let now = self.playing.as_ref().filter(|item| !item.title.is_empty()).map(|item| CastMedia {
            title: item.title.clone(),
            subtitle: item.subtitle.clone(),
            paused: !matches!(status[key::PLAYER_STATE].as_str(), Some(player::PLAYING | player::BUFFERING)),
            position: seconds(&status[key::CURRENT_TIME]),
            measured_at: Instant::now(),
            total: item.total,
            image: item.image.clone(),
        });
        self.media.send_replace(now);
        Ok(())
    }

    async fn perform(&mut self, command: Command) -> Result<()> {
        let Command::SeekBy(by) = command;
        let (Some(app), Some(item), Some(media)) = (self.app.as_ref(), self.playing.as_ref(), self.media.borrow().clone()) else { return Ok(()) };
        let from = if media.paused { media.position } else { media.position + media.measured_at.elapsed() };
        let mut to = (from.as_secs_f64() + f64::from(by)).max(0.0);
        if !item.total.is_zero() {
            to = to.min(item.total.as_secs_f64());
        }
        self.request += 1;
        let seek = json!({ key::TYPE: kind::SEEK, key::MEDIA_SESSION_ID: item.session, key::CURRENT_TIME: to, key::REQUEST_ID: self.request });
        let transport = app.transport.clone();
        self.say(&transport, namespace::MEDIA, seek).await
    }
}
