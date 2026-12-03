//! The Cast channel's vocabulary: its one protobuf message, and the JSON it carries. The field numbers are
//! `cast_channel.proto`'s; the namespaces, message types and keys are as pychromecast uses them
//! (`socket_client.py`, `controllers/receiver.py`, `controllers/media.py`, `controllers/heartbeat.py`).

pub const SENDER: &str = "sender-0";
pub const RECEIVER: &str = "receiver-0";

pub mod namespace {
    pub const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
    pub const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
    pub const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
    pub const MEDIA: &str = "urn:x-cast:com.google.cast.media";
}

pub mod kind {
    pub const CONNECT: &str = "CONNECT";
    pub const CLOSE: &str = "CLOSE";
    pub const PING: &str = "PING";
    pub const PONG: &str = "PONG";
    pub const GET_STATUS: &str = "GET_STATUS";
    pub const RECEIVER_STATUS: &str = "RECEIVER_STATUS";
    pub const MEDIA_STATUS: &str = "MEDIA_STATUS";
    pub const SEEK: &str = "SEEK";
}

pub mod key {
    pub const TYPE: &str = "type";
    pub const REQUEST_ID: &str = "requestId";
    pub const STATUS: &str = "status";
    pub const APPLICATIONS: &str = "applications";
    pub const DISPLAY_NAME: &str = "displayName";
    pub const TRANSPORT_ID: &str = "transportId";
    pub const NAMESPACES: &str = "namespaces";
    pub const NAME: &str = "name";
    pub const MEDIA_SESSION_ID: &str = "mediaSessionId";
    pub const PLAYER_STATE: &str = "playerState";
    pub const CURRENT_TIME: &str = "currentTime";
    pub const MEDIA: &str = "media";
    pub const DURATION: &str = "duration";
    pub const METADATA: &str = "metadata";
    pub const TITLE: &str = "title";
    pub const SUBTITLE: &str = "subtitle";
    pub const ARTIST: &str = "artist";
    pub const SERIES_TITLE: &str = "seriesTitle";
    pub const IMAGES: &str = "images";
    pub const URL: &str = "url";
}

pub mod player {
    pub const PLAYING: &str = "PLAYING";
    pub const BUFFERING: &str = "BUFFERING";
    pub const PAUSED: &str = "PAUSED";
    pub const IDLE: &str = "IDLE";
}

const PROTOCOL_CASTV2_1_0: i32 = 0;
const PAYLOAD_STRING: i32 = 0;

#[derive(Clone, PartialEq, prost::Message)]
pub struct CastMessage {
    #[prost(int32, required, tag = "1")]
    pub protocol_version: i32,
    #[prost(string, required, tag = "2")]
    pub source_id: String,
    #[prost(string, required, tag = "3")]
    pub destination_id: String,
    #[prost(string, required, tag = "4")]
    pub namespace: String,
    #[prost(int32, required, tag = "5")]
    pub payload_type: i32,
    #[prost(string, optional, tag = "6")]
    pub payload_utf8: Option<String>,
    #[prost(bytes = "vec", optional, tag = "7")]
    pub payload_binary: Option<Vec<u8>>,
}

impl CastMessage {
    pub fn json(source: &str, destination: &str, namespace: &str, payload: &serde_json::Value) -> Self {
        Self { protocol_version: PROTOCOL_CASTV2_1_0, source_id: source.into(), destination_id: destination.into(), namespace: namespace.into(), payload_type: PAYLOAD_STRING, payload_utf8: Some(payload.to_string()), payload_binary: None }
    }

    /// The JSON it carries; `Null` for a binary payload or text that is not JSON.
    pub fn payload(&self) -> serde_json::Value {
        self.payload_utf8.as_deref().and_then(|text| serde_json::from_str(text).ok()).unwrap_or_default()
    }
}
